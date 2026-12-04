//! What every front end needs to fly a game, whatever it draws: who acts, when to hand the
//! device over (hot-seat), what to narrate, and the choices made so far towards an action.

use glide_path_rules::{Action, CockpitView, Event, GlidePath, Seat, Step};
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
    /// The last seat shown the cockpit (hot-seat).
    shown_to: Option<Seat>,
    /// The choices made so far towards an action (a die, then a slot, then Focus).
    path: ChoicePath<Step>,
    /// The state the path was started in.
    path_seq: u64,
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
            shown_to: None,
            path: ChoicePath::new(),
            path_seq: 0,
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
            if lines
                .last()
                .is_some_and(|line| !matches!(line, Line::Notice(_) | Line::Request(_)))
            {
                self.last_notice = None;
            }
        }
        if self.model.seq() != self.path_seq {
            // A new state starts the choice over.
            self.path.reset();
            self.path_seq = self.model.seq();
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
        let next = next_actor(&self.model, &self.crew.seats, self.acting);
        if next != self.acting {
            self.acting = next;
            self.path.reset();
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

    /// The options for the next step of the acting seat's action (empty if nobody here acts).
    pub(crate) fn choices(&self) -> Vec<Choice<Step, Action>> {
        self.acting
            .and_then(|seat| self.model.view_of(seat))
            .map_or_default(|view| self.path.options(view))
    }

    /// The steps chosen so far.
    pub(crate) fn steps(&self) -> &[Step] {
        self.path.steps()
    }

    /// Choose option `index`: a finished action to submit, or one step deeper. `None` if
    /// there is no such option.
    pub(crate) fn pick(&mut self, index: usize) -> Option<Picked<Action>> {
        let view = self.acting.and_then(|seat| self.model.view_of(seat))?;
        self.path.pick(view, index)
    }

    /// Undo the last step; `false` if there was none.
    pub(crate) fn back(&mut self) -> bool {
        self.path.back()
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
    current
        .filter(can_act)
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
    use glide_path_rules::{Die, DieId};

    use super::*;
    use crate::setup::tests::{settle, two_people};

    const CPT: Seat = Seat::Captain;
    const FO: Seat = Seat::FirstOfficer;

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
}
