//! What every front end needs to fly a game, whatever it draws: who acts, when to hand the
//! device over (hot-seat), what to narrate, and the choices made so far towards an action.

use glide_path_rules::{Action, CockpitView, Danger, Event, GlidePath, Seat, Step};
use tabletop_core::LegalActions;
use tabletop_core::choice::{ActionTree, Choice, ChoicePath, Picked};
use tabletop_session::{Notice, SeatHandle};
use tabletop_table::{Happening, Model};

use crate::setup::Table;

/// Who is at this computer, and whose eyes the narration uses.
#[derive(Debug, Clone)]
pub(crate) struct Crew {
    /// The seats played here.
    pub(crate) seats: Vec<Seat>,
    /// The seat whose events are narrated (`None`: the watched seat).
    pub(crate) narrator: Option<Seat>,
}

impl Crew {
    /// The seats `table` plays here.
    pub(crate) fn of(table: &Table) -> Self {
        let seats: Vec<Seat> = table.controlled().iter().map(SeatHandle::seat).collect();
        Self {
            narrator: seats.first().copied(),
            seats,
        }
    }

    /// Both seats at this computer.
    pub(crate) const fn hot_seat(&self) -> bool {
        self.seats.len() > 1
    }
}

/// A line of narration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Line {
    /// Something that happened in the game.
    Event(String),
    /// An action was refused.
    Rejected(String),
    /// News from the session.
    Notice(String),
    /// The other pilot asks for something; the table may agree or refuse.
    Request(String),
}

/// A game in progress, as one front end sees it.
#[derive(Debug)]
pub(crate) struct Flight {
    crew: Crew,
    model: Model<GlidePath>,
    /// The seat whose choices are shown.
    acting: Option<Seat>,
    /// A hot-seat pilot explicitly selected for an optional out-of-turn action.
    switched: bool,
    /// The last seat shown the cockpit (hot-seat).
    shown_to: Option<Seat>,
    /// The choices made so far towards an action (a die, then a slot, then Focus).
    path: ChoicePath<Step>,
    /// The state the path was started in.
    path_seq: u64,
    /// A finished action held back until the pilot confirms it, and why.
    pending: Option<(Action, Danger)>,
    /// The latest session news, to say it once when several update sources bring it.
    last_notice: Option<String>,
}

impl Flight {
    /// Start following the game `table` plays.
    pub(crate) fn new(table: &Table) -> Self {
        Self {
            crew: Crew::of(table),
            model: Model::default(),
            acting: None,
            switched: false,
            shown_to: None,
            path: ChoicePath::new(),
            path_seq: 0,
            pending: None,
            last_notice: None,
        }
    }

    pub(crate) const fn crew(&self) -> &Crew {
        &self.crew
    }

    pub(crate) const fn model(&self) -> &Model<GlidePath> {
        &self.model
    }

    pub(crate) const fn model_mut(&mut self) -> &mut Model<GlidePath> {
        &mut self.model
    }

    /// Apply every pending update; the lines to narrate.
    pub(crate) fn poll(&mut self, table: &Table) -> Vec<Line> {
        let mut lines = Vec::new();
        for happening in self.model.poll(table) {
            let interrupts_notice = !matches!(&happening, Happening::Notice(_));
            match happening {
                Happening::State { source, events } if source == self.crew.narrator => {
                    lines.extend(
                        events
                            .iter()
                            .filter(|e| shown(e, &self.crew))
                            .map(|e| Line::Event(e.to_string())),
                    );
                }
                Happening::State { .. } | Happening::Closed => {}
                Happening::Rejected(error) => lines.push(Line::Rejected(error)),
                Happening::Notice(notice) => {
                    let text = notice.to_string();
                    if self.last_notice.as_ref() == Some(&text) {
                        continue;
                    }
                    self.last_notice = Some(text.clone());
                    let asks_us =
                        matches!(&notice, Notice::Proposed { by, .. } if !table.is_mine(*by));
                    lines.push(if asks_us {
                        Line::Request(text)
                    } else {
                        Line::Notice(text)
                    });
                    continue;
                }
            }
            // Anything else in between makes the next notice news again.
            if interrupts_notice {
                self.last_notice = None;
            }
        }
        if self.model.seq() != self.path_seq {
            // A new state starts the choice over.
            self.path.reset();
            self.pending = None;
            self.path_seq = self.model.seq();
            self.switched = false;
        }
        lines
    }

    /// How the game ended, once it has: the outcome, or why the session closed. A finished
    /// game's network ticket is forgotten (there is nothing to come back to).
    pub(crate) fn result(&self, table: &Table) -> Option<String> {
        if let Some(outcome) = self.model.outcome() {
            table.forget_ticket();
            return Some(outcome.to_string());
        }
        self.model.ended_text()
    }

    /// Work out who acts now. Returns the seat to hand the device to first, if the hot-seat
    /// game moves to a pilot who has not been shown the cockpit yet (call
    /// [`Flight::handed_over`] once they are looking).
    pub(crate) fn advance(&mut self) -> Option<Seat> {
        let next = if self.switched
            && self.acting.is_some_and(|seat| {
                self.model
                    .view_of(seat)
                    .is_some_and(|view| !view.options(&[]).is_empty())
            }) {
            self.acting
        } else {
            next_actor(&self.model, &self.crew.seats, self.acting)
        };
        if next != self.acting {
            self.acting = next;
            self.path.reset();
            self.pending = None;
        }
        self.acting
            .filter(|seat| self.crew.hot_seat() && self.shown_to != Some(*seat))
    }

    /// `seat` is now the one looking at the screen.
    pub(crate) const fn handed_over(&mut self, seat: Seat) {
        self.shown_to = Some(seat);
    }

    /// The seat whose choices are shown.
    pub(crate) const fn acting(&self) -> Option<Seat> {
        self.acting
    }

    /// Whether the other local pilot has an action available.
    pub(crate) fn can_switch(&self) -> bool {
        self.crew.hot_seat()
            && self.acting.is_some_and(|seat| {
                self.model
                    .view_of(seat.partner())
                    .is_some_and(|view| !view.options(&[]).is_empty())
            })
    }

    /// Hand control to the other local pilot without revealing their hand.
    pub(crate) fn switch_actor(&mut self) -> bool {
        if !self.can_switch() {
            return false;
        }
        self.acting = self.acting.map(Seat::partner);
        self.switched = true;
        self.path.reset();
        self.pending = None;
        true
    }

    /// The cockpit to show: the acting seat's, else the last one shown, else the first seat
    /// played here, else the watched one (computer-only games).
    pub(crate) fn view(&self) -> Option<&CockpitView> {
        let seat = self
            .acting
            .or(self.shown_to)
            .or_else(|| self.crew.seats.first().copied());
        match seat {
            Some(seat) => self.model.view_of(seat),
            None => self.model.view(),
        }
    }

    /// The options for the next step of the acting seat's action (empty if nobody here acts,
    /// or while a risky action waits for confirmation).
    pub(crate) fn choices(&self) -> Vec<Choice<Step, Action>> {
        if self.pending.is_some() {
            return Vec::new();
        }
        self.acting
            .and_then(|seat| self.model.view_of(seat))
            .map_or_default(|view| self.path.options(view))
    }

    /// The steps chosen so far.
    pub(crate) fn steps(&self) -> &[Step] {
        self.path.steps()
    }

    /// Choose option `index`: a finished action to submit, or one step deeper. `None` if
    /// there is no such option. A finished action that would lose the game (or leave the
    /// pilot's controls short of dice) is held back instead: see [`Flight::warning`].
    pub(crate) fn pick(&mut self, index: usize) -> Option<Picked<Action>> {
        if self.pending.is_some() {
            return None;
        }
        let view = self.acting.and_then(|seat| self.model.view_of(seat))?;
        pick_step(view, &mut self.path, &mut self.pending, index)
    }

    /// Why the action just chosen is held back, until it is confirmed or taken back.
    pub(crate) fn warning(&self) -> Option<&Danger> {
        self.pending.as_ref().map(|(_, danger)| danger)
    }

    /// Go ahead with the held-back action: it is returned, to submit.
    pub(crate) fn confirm(&mut self) -> Option<Action> {
        let (action, _) = self.pending.take()?;
        self.path.reset();
        Some(action)
    }

    /// Undo the last step (or drop the held-back action); `false` if there was none.
    pub(crate) fn back(&mut self) -> bool {
        self.pending.take().is_some() || self.path.back()
    }

    /// Send `action` for the acting seat.
    pub(crate) fn submit(&self, table: &Table, action: Action) {
        if let Some(handle) = table
            .controlled()
            .iter()
            .find(|h| Some(h.seat()) == self.acting)
        {
            // A closed session shows up as the game ending on the next poll.
            let _ = handle.submit(action);
        }
    }
}

fn pick_step(
    view: &CockpitView,
    path: &mut ChoicePath<Step>,
    pending: &mut Option<(Action, Danger)>,
    index: usize,
) -> Option<Picked<Action>> {
    let choice = view.options(path.steps()).into_iter().nth(index)?;
    let action = match &choice {
        Choice::Done(_, action) => Some(action.clone()),
        Choice::More(Step::Slot(slot)) => implicit_no_focus(view, path.steps(), *slot),
        Choice::More(_) => None,
    };
    if let Some(action) = action {
        if let Some(danger) = warning(view, &action) {
            *pending = Some((action, danger));
            return Some(Picked::Deeper);
        }
        if matches!(choice, Choice::More(_)) {
            path.reset();
            return Some(Picked::Action(action));
        }
    }
    path.pick(view, index)
}

fn implicit_no_focus(
    view: &CockpitView,
    steps: &[Step],
    slot: glide_path_rules::SlotId,
) -> Option<Action> {
    let mut path = steps.to_vec();
    path.push(Step::Slot(slot));
    match view.options(&path).as_slice() {
        [Choice::Done(Step::Focus(0), action)] => Some(action.clone()),
        _ => None,
    }
}

/// Why `action` deserves a second thought, unless every legal action does (then there is
/// nothing better to warn towards).
fn warning(view: &CockpitView, action: &Action) -> Option<Danger> {
    let danger = view.danger(action)?;
    view.legal_actions()
        .iter()
        .any(|other| view.danger(other).is_none())
        .then_some(danger)
}

/// The seat played here that should act now: `current` while it still has choices, else
/// the first seat that has some.
pub(crate) fn next_actor(
    model: &Model<GlidePath>,
    seats: &[Seat],
    current: Option<Seat>,
) -> Option<Seat> {
    if model.outcome().is_some() {
        return None;
    }
    let can_act = |seat: &Seat| {
        model
            .view_of(*seat)
            .is_some_and(|view| !view.options(&[]).is_empty())
    };
    let required = |seat: &Seat| {
        model.view_of(*seat).is_some_and(|view| match &view.phase {
            glide_path_rules::Phase::Placement { active, .. } => active == seat,
            glide_path_rules::Phase::Stalled { passed, .. } => !passed.contains(seat),
            glide_path_rules::Phase::Reroll { done, .. } => !done.contains(seat),
            glide_path_rules::Phase::Window { waiting, .. } => waiting.contains(seat),
            glide_path_rules::Phase::Briefing { ready } => !ready.contains(seat),
            glide_path_rules::Phase::Finished(_) => false,
        })
    };
    current
        .filter(|seat| required(seat) && can_act(seat))
        .or_else(|| {
            seats
                .iter()
                .copied()
                .find(|seat| required(seat) && can_act(seat))
        })
        .or_else(|| current.filter(can_act))
        .or_else(|| seats.iter().copied().find(can_act))
}

/// Whether to narrate `event`: a pilot's unplaced dice only show on their cockpit in hot-seat
/// games (the other pilot may be looking), and the game's end is announced separately.
pub(crate) fn shown(event: &Event, crew: &Crew) -> bool {
    if crew.hot_seat() && event.reveals_hand().is_some() {
        return false;
    }
    !matches!(event, Event::GameOver(_))
}

#[cfg(test)]
mod tests {
    use std::thread;
    use std::time::{Duration, Instant};

    use glide_path_rules::{Catalogue, Die, DieId, GlidePath, SlotId, StationKind};
    use tabletop_core::Engine;

    use super::*;
    use crate::setup::tests::{settle, two_people, two_people_with_ability};

    const CPT: Seat = Seat::Captain;
    const FO: Seat = Seat::FirstOfficer;

    #[test]
    fn only_a_single_no_focus_placement_is_implicit() -> Result<(), String> {
        let catalogue =
            Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
                .map_err(|error| error.to_string())?;
        let scenario = catalogue
            .scenario("S00")
            .map_err(|error| error.to_string())?;
        let (mut engine, _) =
            Engine::<GlidePath>::new(scenario, 9).map_err(|error| error.to_string())?;
        for seat in [CPT, FO] {
            engine
                .submit(seat, Action::Ready, Duration::ZERO)
                .map_err(|error| error.to_string())?;
        }
        let mut view = engine.view(CPT);
        view.focus_tokens = 2;
        view.hand.first_mut().ok_or("no dice")?.value = 2;
        let die = *view.hand.first().ok_or("no die")?;
        let steps = [Step::Die(die)];
        for station in [StationKind::Gear, StationKind::Brakes] {
            let slot = SlotId::new(station, 0);
            let mut path = ChoicePath::new();
            let mut pending = None;
            let die_choice = path
                .options(&view)
                .iter()
                .position(|choice| *choice.step() == Step::Die(die))
                .ok_or("die choice")?;
            assert_eq!(
                pick_step(&view, &mut path, &mut pending, die_choice),
                Some(Picked::Deeper)
            );
            let slot_choice = path
                .options(&view)
                .iter()
                .position(|choice| *choice.step() == Step::Slot(slot))
                .ok_or("slot choice")?;
            assert_eq!(
                pick_step(&view, &mut path, &mut pending, slot_choice),
                Some(Picked::Action(Action::PlaceDie {
                    die: die.id,
                    slot,
                    focus: 0
                }))
            );
            assert_eq!(path.steps(), &[]);
            assert!(pending.is_none());
        }
        assert_eq!(
            implicit_no_focus(&view, &steps, SlotId::new(StationKind::Gear, 1)),
            None
        );
        assert_eq!(
            implicit_no_focus(&view, &steps, SlotId::new(StationKind::Comms, 0)),
            None
        );
        Ok(())
    }

    #[test]
    fn hot_seat_never_narrates_a_hand() {
        let die = Die {
            id: DieId(0),
            value: 5,
        };
        let hidden = [
            Event::DiceRolled {
                seat: CPT,
                dice: vec![die],
            },
            Event::Rerolled {
                seat: CPT,
                dice: vec![die],
            },
            Event::DieTurned { seat: CPT, die },
        ];
        let both = Crew {
            seats: Seat::ALL.to_vec(),
            narrator: Some(CPT),
        };
        let one = Crew {
            seats: vec![CPT],
            narrator: Some(CPT),
        };
        for event in &hidden {
            assert!(!shown(event, &both), "{event}");
            assert!(shown(event, &one), "{event}");
        }
        assert!(shown(&Event::RetryCollected, &both));
    }

    #[test]
    fn a_non_notice_happening_resets_notice_suppression() -> Result<(), String> {
        let table = two_people(17)?;
        let mut flight = Flight::new(&table);
        flight.crew.narrator = Some(CPT);
        let start = Instant::now();
        while flight.view().is_none() {
            flight.poll(&table);
            if start.elapsed() > Duration::from_secs(2) {
                return Err("the initial state was not received".to_owned());
            }
            thread::sleep(Duration::from_millis(1));
        }
        flight.last_notice = Some("same notice".to_owned());
        let officer = table
            .controlled()
            .iter()
            .find(|handle| handle.seat() == FO)
            .ok_or("no First Officer handle")?;
        officer
            .submit(Action::Ready)
            .map_err(|error| error.to_string())?;

        let sequence = flight.model().seq();
        let start = Instant::now();
        loop {
            let lines = flight.poll(&table);
            if flight.model().seq() > sequence {
                assert!(lines.iter().all(|line| matches!(line, Line::Event(_))));
                break;
            }
            if start.elapsed() > Duration::from_secs(2) {
                return Err("the First Officer's state update was not received".to_owned());
            }
            thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(flight.last_notice, None);
        let _ = table.leave();
        Ok(())
    }

    #[test]
    fn the_seat_with_choices_acts_next() -> Result<(), String> {
        let both = [CPT, FO];
        let table = two_people(7)?;
        let mut model = Model::default();
        settle(&table, &mut model, |m| next_actor(m, &both, None).is_some())?;
        // The Briefing: either pilot may act, and the one acting keeps the keyboard.
        assert_eq!(next_actor(&model, &both, None), Some(CPT));
        assert_eq!(next_actor(&model, &both, Some(FO)), Some(FO));
        let captain = table
            .controlled()
            .iter()
            .find(|h| h.seat() == CPT)
            .ok_or("no Captain")?;
        captain.submit(Action::Ready).map_err(|e| e.to_string())?;
        // Once the Captain is ready, only the First Officer has anything to do.
        settle(&table, &mut model, |m| {
            next_actor(m, &both, Some(CPT)) == Some(FO)
        })?;
        let _ = table.leave();
        Ok(())
    }

    #[test]
    fn hot_seat_hands_over_once_per_pilot() -> Result<(), String> {
        let table = two_people(9)?;
        let mut flight = Flight::new(&table);
        settle(&table, flight.model_mut(), |m| {
            next_actor(m, &[CPT, FO], None).is_some()
        })?;
        flight.poll(&table);
        // The Captain acts first and must be handed the device.
        assert_eq!(flight.advance(), Some(CPT));
        assert_eq!(flight.view().map(|v| v.me), Some(CPT));
        flight.handed_over(CPT);
        assert_eq!(flight.advance(), None);
        // Readying hands the device to the First Officer.
        let ready = flight
            .choices()
            .iter()
            .position(|c| matches!(c.step(), Step::Ready))
            .ok_or("no Ready choice")?;
        match flight.pick(ready) {
            Some(Picked::Action(action)) => flight.submit(&table, action),
            other => return Err(format!("expected an action, got {other:?}")),
        }

        settle(&table, flight.model_mut(), |m| {
            next_actor(m, &[CPT, FO], Some(CPT)) == Some(FO)
        })?;
        flight.poll(&table);
        assert_eq!(flight.advance(), Some(FO));
        flight.handed_over(FO);
        assert_eq!(flight.view().map(|v| v.me), Some(FO));
        let _ = table.leave();
        Ok(())
    }

    #[test]
    fn hot_seat_prioritises_the_active_pilot_and_can_switch_for_an_ability() -> Result<(), String> {
        use glide_path_rules::{AbilityId, Action, Phase, StationKind};
        use tabletop_core::LegalActions;
        let table = two_people_with_ability(9, Some(AbilityId::Adaptation))?;
        crate::setup::tests::brief(&table)?;
        let mut flight = Flight::new(&table);
        settle(&table, flight.model_mut(), |model| {
            model
                .view_of(CPT)
                .is_some_and(|view| matches!(view.phase, Phase::Placement { .. }))
        })?;
        flight.poll(&table);
        assert_eq!(flight.advance(), Some(CPT));
        flight.handed_over(CPT);
        let action = flight.view().ok_or("no Captain view")?.legal_actions().into_iter()
            .find(|action| matches!(action, Action::PlaceDie { slot, focus: 0, .. } if slot.station == StationKind::Attitude))
            .ok_or("no Attitude placement")?;
        flight.submit(&table, action);
        settle(&table, flight.model_mut(), |model| {
            model
                .view_of(FO)
                .is_some_and(|view| matches!(view.phase, Phase::Placement { active: FO, .. }))
        })?;
        flight.poll(&table);
        assert_eq!(flight.advance(), Some(FO));
        flight.handed_over(FO);
        assert!(flight.can_switch());
        assert!(flight.switch_actor());
        assert_eq!(flight.advance(), Some(CPT));
        let _ = table.leave();
        Ok(())
    }

    /// Play `seed` to the end, choosing option `seq % n`; how many choices were held back.
    fn play_watching_warnings(seed: u64) -> Result<usize, String> {
        let table = two_people(seed)?;
        let mut flight = Flight::new(&table);
        let start = Instant::now();
        let mut warned = 0;
        while flight.result(&table).is_none() {
            if start.elapsed() > Duration::from_secs(30) {
                return Err(format!("seed {seed}: the game never ended"));
            }
            flight.poll(&table);
            if let Some(seat) = flight.advance() {
                flight.handed_over(seat);
            }
            let choices = flight.choices().len();
            if choices == 0 {
                thread::sleep(Duration::from_millis(1));
                continue;
            }
            let seq = flight.model().seq();
            let index = usize::try_from(seq).unwrap_or_default() % choices;
            let action = match flight.pick(index) {
                Some(Picked::Action(action)) => action,
                Some(Picked::Deeper) if flight.warning().is_some() => {
                    // Held back: nothing else to choose until it is confirmed or dropped.
                    assert_eq!(flight.choices().len(), 0);
                    assert_eq!(flight.pick(0), None);
                    assert!(flight.back());
                    assert_eq!(flight.choices().len(), choices);
                    assert_eq!(flight.pick(index), Some(Picked::Deeper));
                    warned += 1;
                    flight.confirm().ok_or("nothing to confirm")?
                }
                Some(Picked::Deeper) => continue,
                None => return Err(format!("seed {seed}: option {index} is gone")),
            };
            flight.submit(&table, action);
            while flight.model().seq() == seq && flight.result(&table).is_none() {
                if start.elapsed() > Duration::from_secs(30) {
                    return Err(format!("seed {seed}: the move never landed"));
                }
                flight.poll(&table);
                thread::sleep(Duration::from_millis(1));
            }
        }
        let _ = table.leave();
        Ok(warned)
    }

    #[test]
    fn a_risky_choice_waits_for_confirmation() -> Result<(), String> {
        let mut warned = 0;
        for seed in 0..6 {
            warned += play_watching_warnings(seed)?;
        }
        assert!(warned > 0, "no choice was ever risky");
        Ok(())
    }
}
