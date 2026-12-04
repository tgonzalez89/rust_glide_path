//! What one pilot sees, and the actions offered to them one choice at a time.

use std::fmt;

use serde::{Deserialize, Serialize};
use tabletop_core::LegalActions;
use tabletop_core::choice::{ActionTree, Choice, all_actions};

use crate::abilities::{Abilities, AbilityId, AbilityState, AbilityUse};
use crate::flight::{Descent, Route, Weather};
use crate::game::{Action, GlidePath, Phase, Window};
use crate::modules::{Modules, Source};
use crate::outcome::{Outcome, RuleError};
use crate::panel::{Panel, focused};
use crate::placing::Placing;
use crate::tuning::Tuning;
use crate::types::{Die, DieId, Seat, SlotId, StationKind};

/// One pilot's view: everything public, plus their own dice. The partner's dice only show
/// as a count.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CockpitView {
    /// Whose view this is.
    pub me: Seat,
    /// What the game is waiting for.
    pub phase: Phase,
    /// Round number (from 1).
    pub round: u16,
    /// The panel.
    pub panel: Panel,
    /// The route, with live traffic and the plane's position.
    pub route: Route,
    /// The descent profile and the current step.
    pub descent: Descent,
    /// The plane's roll.
    pub tilt: i8,
    /// Low drag threshold.
    pub low: u8,
    /// High drag threshold.
    pub high: u8,
    /// Brake rating.
    pub brake_rating: u8,
    /// Focus tokens the crew holds.
    pub focus_tokens: u8,
    /// Retry tokens available.
    pub retry: u8,
    /// Retry tokens still to come.
    pub retry_supply: u8,
    /// Traffic tokens in the supply.
    pub traffic_supply: u8,
    /// The final round's speed, once Thrust resolved.
    pub final_speed: Option<u8>,
    /// This pilot's unplaced dice.
    pub hand: Vec<Die>,
    /// How many unplaced dice the partner has.
    pub partner_dice: usize,
    /// Dice still to come from this pilot's reserve (Low Visibility).
    pub reserve: u8,
    /// Dice still to come from the partner's reserve.
    pub partner_reserve: u8,
    /// The active modules and their state.
    pub modules: Modules,
    /// The special abilities in play and what is used up.
    pub abilities: Abilities,
    /// Balance values.
    pub tuning: Tuning,
}

impl CockpitView {
    pub(crate) fn new(game: &GlidePath, me: Seat) -> Self {
        let core = &game.core;
        Self {
            me,
            phase: game.phase.clone(),
            round: core.round,
            panel: core.panel.clone(),
            route: core.route.clone(),
            descent: core.descent.clone(),
            tilt: core.tilt,
            low: core.low,
            high: core.high,
            brake_rating: core.brake_rating,
            focus_tokens: core.focus,
            retry: core.retry,
            retry_supply: core.retry_supply,
            traffic_supply: core.traffic_supply,
            final_speed: core.final_speed,
            hand: core.hands.get(me).clone(),
            partner_dice: core.hands.get(me.partner()).len(),
            reserve: *core.reserve.get(me),
            partner_reserve: *core.reserve.get(me.partner()),
            modules: core.modules.clone(),
            abilities: core.abilities.clone(),
            tuning: core.tuning.clone(),
        }
    }

    /// The weather this round.
    #[must_use]
    pub fn weather(&self) -> &[Weather] {
        self.descent.step().map_or(&[], |s| s.weather.as_slice())
    }

    /// The placement rules as they stand.
    const fn placing_rules(&self) -> Placing<'_> {
        Placing {
            panel: &self.panel,
            modules: &self.modules,
            abilities: &self.abilities,
            focus: self.focus_tokens,
        }
    }

    /// The outcome, once the game is over.
    #[must_use]
    pub const fn outcome(&self) -> Option<&Outcome> {
        match &self.phase {
            Phase::Finished(outcome) => Some(outcome),
            _ => None,
        }
    }

    /// The die in hand with this id.
    fn die(&self, id: DieId) -> Option<Die> {
        self.hand.iter().find(|d| d.id == id).copied()
    }

    /// The slots this pilot may put `die` on now: on their turn, or (Cross-Check) Comms only.
    /// The Training slot is listed when the die can train. Empty when they may not place.
    #[must_use]
    pub fn targets(&self, die: DieId) -> Vec<SlotId> {
        match (self.turn(), self.die(die)) {
            (Some(turn), Some(die)) => self.targets_of(die, turn),
            _ => Vec::new(),
        }
    }

    /// The Focus adjustments that make `die` legal on `slot` now, smallest first (empty for
    /// the Training slot: training takes no Focus).
    #[must_use]
    pub fn focus_choices(&self, die: DieId, slot: SlotId) -> Vec<i8> {
        match (self.turn(), self.die(die)) {
            (Some(turn), Some(die)) if turn.allows(slot) => {
                self.placing_rules().focus_choices(self.me, die, slot)
            }
            _ => Vec::new(),
        }
    }

    /// Every complete placement of `die` this pilot may make now (each slot, Focus and reach,
    /// or training with each token slot).
    #[must_use]
    pub fn placements_for(&self, die: DieId) -> Vec<Action> {
        fn walk(view: &CockpitView, path: &mut Vec<Step>, out: &mut Vec<Action>) {
            for choice in view.options(path) {
                match choice {
                    Choice::Done(_, action) => out.push(action),
                    Choice::More(step) => {
                        path.push(step);
                        walk(view, path, out);
                        path.pop();
                    }
                }
            }
        }
        let mut out = Vec::new();
        if let Some(die) = self.die(die) {
            walk(self, &mut vec![Step::Die(die)], &mut out);
        }
        out
    }

    fn targets_of(&self, die: Die, turn: Turn) -> Vec<SlotId> {
        let mut slots = self.placing_rules().targets(self.me, die);
        slots.retain(|slot| turn.allows(*slot));
        slots
    }

    fn fits_now(&self, die: Die, slot: SlotId, turn: Turn) -> bool {
        turn.allows(slot) && self.placing_rules().fits_somehow(self.me, die, slot)
    }

    /// Where `ability` stands for this pilot, if it is in play.
    #[must_use]
    pub fn ability_state(&self, ability: AbilityId) -> Option<AbilityState> {
        self.abilities.state(ability, self.me)
    }

    /// The most Focus tokens the crew may hold.
    #[must_use]
    pub fn focus_capacity(&self) -> u8 {
        crate::formulas::focus_capacity(&self.tuning, &self.abilities)
    }

    /// Whether `slot` is out of action because of an active fault.
    #[must_use]
    pub fn disabled(&self, slot: SlotId) -> bool {
        self.modules.disabled(slot)
    }

    /// Why this pilot may not put a die showing `value` on `slot`, if they may not. Only the
    /// slot's own rules: it ignores Focus, whose turn it is, Cross-Check and that Training
    /// takes a token (see [`CockpitView::targets`] for where a die may go now).
    ///
    /// # Errors
    ///
    /// Returns the reason.
    pub fn value_fits(&self, value: u8, slot: SlotId) -> Result<(), RuleError> {
        self.placing_rules().fits(self.me, value, slot, Source::Die)
    }

    /// Dice in hand, one per distinct value (equal dice are interchangeable).
    fn distinct_dice(&self) -> Vec<Die> {
        let mut distinct: Vec<Die> = Vec::new();
        for die in &self.hand {
            if !distinct.iter().any(|d| d.value == die.value) {
                distinct.push(*die);
            }
        }
        distinct
    }

    /// How this pilot may place now, if at all.
    fn turn(&self) -> Option<Turn> {
        match &self.phase {
            Phase::Placement { active, .. } if *active == self.me => Some(Turn::Own),
            Phase::Window {
                window: Window::CrossCheck { .. },
                waiting,
            } if waiting.contains(&self.me) => Some(Turn::CrossCheck),
            _ => None,
        }
    }

    fn placement_options(&self, retried: bool, turn: Turn) -> Vec<Choice<Step, Action>> {
        let mut options: Vec<_> = self
            .distinct_dice()
            .into_iter()
            .filter(|die| !self.targets_of(*die, turn).is_empty())
            .map(|die| Choice::More(Step::Die(die)))
            .collect();
        if turn == Turn::CrossCheck {
            options.push(Choice::Done(Step::Pass, Action::Pass));
            return options;
        }
        if self.retry > 0 && !retried {
            options.push(Choice::Done(Step::SpendRetry, Action::SpendRetry));
        }
        options.extend(self.ability_options());
        options
    }

    /// Abilities this pilot may use on their turn.
    fn ability_options(&self) -> Vec<Choice<Step, Action>> {
        let available = |ability| self.abilities.available(ability, self.me);
        let mut options = Vec::new();
        for (ability, using) in [
            (AbilityId::SteadyHands, AbilityUse::SteadyHands),
            (AbilityId::FeatheredThrottle, AbilityUse::FeatheredThrottle),
        ] {
            if self
                .abilities
                .can_arm(ability, self.me, &self.panel, &self.descent, &self.modules)
            {
                options.push(Choice::Done(
                    Step::Ability(ability),
                    Action::UseAbility(using),
                ));
            }
        }
        for ability in [AbilityId::SecondLook, AbilityId::MirrorImage] {
            if available(ability) && !self.hand.is_empty() {
                options.push(Choice::More(Step::Ability(ability)));
            }
        }
        options
    }

    /// The dice an ability can target.
    fn ability_targets(&self, ability: AbilityId) -> Vec<Choice<Step, Action>> {
        self.distinct_dice()
            .into_iter()
            .filter_map(|die| {
                let using = match ability {
                    AbilityId::SecondLook => AbilityUse::SecondLook { die: die.id },
                    AbilityId::MirrorImage => AbilityUse::MirrorImage { die: die.id },
                    _ => return None,
                };
                Some(Choice::Done(Step::Die(die), Action::UseAbility(using)))
            })
            .collect()
    }

    /// Whether a die on `slot` also chooses how far it reaches (Tower Liaison).
    fn reaches(&self, slot: SlotId) -> bool {
        self.placing_rules().reaches(slot)
    }

    fn focus_options(&self, die: Die, slot: SlotId) -> Vec<i8> {
        self.placing_rules().focus_choices(self.me, die, slot)
    }

    /// The last choice of a placement: done, or (Tower Liaison on Comms) one more step.
    fn finish(&self, die: Die, slot: SlotId, focus: i8, step: Step) -> Choice<Step, Action> {
        if self.reaches(slot) {
            Choice::More(step)
        } else {
            Choice::Done(
                step,
                Action::PlaceDie {
                    die: die.id,
                    slot,
                    focus,
                },
            )
        }
    }

    /// Tower Liaison: clear traffic `value - 1` or `value` segments ahead.
    fn reach_options(&self, die: Die, slot: SlotId, focus: i8) -> Vec<Choice<Step, Action>> {
        let Ok(value) = focused(die.value, focus, self.focus_tokens) else {
            return Vec::new();
        };
        vec![
            Choice::Done(
                Step::Ahead(value - 1),
                Action::PlaceDie {
                    die: die.id,
                    slot,
                    focus,
                },
            ),
            Choice::Done(
                Step::Ahead(value),
                Action::PlaceFar {
                    die: die.id,
                    slot,
                    focus,
                },
            ),
        ]
    }

    fn slot_options(&self, die: Die, turn: Turn) -> Vec<Choice<Step, Action>> {
        self.targets_of(die, turn)
            .into_iter()
            .map(|slot| {
                if slot.station == StationKind::Training || self.focus_tokens > 0 {
                    Choice::More(Step::Slot(slot))
                } else {
                    self.finish(die, slot, 0, Step::Slot(slot))
                }
            })
            .collect()
    }

    fn token_options(&self, die: Die) -> Vec<Choice<Step, Action>> {
        self.placing_rules()
            .token_slots(self.me, die)
            .into_iter()
            .map(|token_slot| {
                Choice::Done(
                    Step::Token(token_slot),
                    Action::Train {
                        die: die.id,
                        token_slot,
                    },
                )
            })
            .collect()
    }

    fn reroll_options(&self) -> Vec<Choice<Step, Action>> {
        let count = self.hand.len().min(8);
        (0..1_u16 << count)
            .map(|mask| {
                let dice: Vec<DieId> = self
                    .hand
                    .iter()
                    .enumerate()
                    .filter(|(index, _)| mask & (1 << index) != 0)
                    .map(|(_, die)| die.id)
                    .collect();
                Choice::Done(Step::Reroll(dice.clone()), Action::SubmitReroll { dice })
            })
            .collect()
    }

    /// The placement choices after `path` (a die, a slot, Focus, reach).
    fn placement_path(&self, path: &[Step], turn: Turn) -> Vec<Choice<Step, Action>> {
        let die = match path.first() {
            Some(Step::Die(die)) if self.hand.contains(die) => *die,
            _ => return Vec::new(),
        };
        match path.get(1..).unwrap_or_default() {
            [] => self.slot_options(die, turn),
            [Step::Slot(slot)] if !self.fits_now(die, *slot, turn) => Vec::new(),
            [Step::Slot(slot)] if slot.station == StationKind::Training => self.token_options(die),
            [Step::Slot(slot)] if self.focus_tokens > 0 => self
                .focus_options(die, *slot)
                .into_iter()
                .map(|focus| self.finish(die, *slot, focus, Step::Focus(focus)))
                .collect(),
            [Step::Slot(slot)] if self.reaches(*slot) => self.reach_options(die, *slot, 0),
            [Step::Slot(slot), Step::Focus(focus)]
                if self.reaches(*slot) && self.focus_options(die, *slot).contains(focus) =>
            {
                self.reach_options(die, *slot, *focus)
            }
            _ => Vec::new(),
        }
    }
}

/// How a pilot may place: on their own turn, or out of turn on Comms only (Cross-Check).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Turn {
    Own,
    CrossCheck,
}

impl Turn {
    fn allows(self, slot: SlotId) -> bool {
        self == Self::Own || slot.station == StationKind::Comms
    }
}

/// One decision while building an action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// End the Briefing.
    Ready,
    /// Use this die.
    Die(Die),
    /// On this slot.
    Slot(SlotId),
    /// Changing it with this much Focus.
    Focus(i8),
    /// Clearing traffic this many segments ahead (Tower Liaison).
    Ahead(u8),
    /// Spend a Retry token.
    SpendRetry,
    /// Reroll these dice.
    Reroll(Vec<DieId>),
    /// Put the trainee token here.
    Token(SlotId),
    /// Set this die aside (Engine Out).
    SetAside(Die),
    /// Use this ability.
    Ability(AbilityId),
    /// Decline to react.
    Pass,
}

impl fmt::Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ready => f.write_str("ready"),
            Self::Die(die) => write!(f, "die {}...", die.value),
            Self::Slot(slot) => write!(f, "on {slot}"),
            Self::Focus(0) => f.write_str("no Focus"),
            Self::Focus(focus) => write!(f, "Focus {focus:+}"),
            Self::Ahead(ahead) => write!(f, "clear traffic {ahead} ahead"),
            Self::SpendRetry => f.write_str("spend a Retry token"),
            Self::Reroll(dice) if dice.is_empty() => f.write_str("keep all dice"),
            Self::Reroll(dice) => {
                let dice: Vec<String> = dice.iter().map(ToString::to_string).collect();
                write!(f, "reroll {}", dice.join(", "))
            }
            Self::Token(slot) => write!(f, "trainee token on {slot}"),
            Self::SetAside(die) => write!(f, "set aside a {}", die.value),
            Self::Ability(ability) => write!(f, "use {ability}"),
            Self::Pass => f.write_str("pass"),
        }
    }
}

impl ActionTree for CockpitView {
    type Action = Action;
    type Step = Step;

    fn options(&self, path: &[Step]) -> Vec<Choice<Step, Action>> {
        match (&self.phase, path) {
            (Phase::Briefing { ready }, []) if !ready.contains(&self.me) => {
                vec![Choice::Done(Step::Ready, Action::Ready)]
            }
            (Phase::Reroll { done, .. }, []) if !done.contains(&self.me) => self.reroll_options(),
            (Phase::SetAside { done, .. }, []) if !done.contains(&self.me) => self
                .distinct_dice()
                .into_iter()
                .map(|die| Choice::Done(Step::SetAside(die), Action::SetAside { die: die.id }))
                .collect(),
            (
                Phase::Window {
                    window: Window::CalmVoice { .. },
                    waiting,
                },
                [],
            ) if waiting.contains(&self.me) => vec![
                Choice::Done(
                    Step::Ability(AbilityId::CalmVoice),
                    Action::UseAbility(AbilityUse::CalmVoice),
                ),
                Choice::Done(Step::Pass, Action::Pass),
            ],
            (Phase::Placement { retried, .. }, []) if self.turn().is_some() => {
                self.placement_options(*retried, Turn::Own)
            }
            (Phase::Window { .. }, []) if self.turn().is_some() => {
                self.placement_options(false, Turn::CrossCheck)
            }
            (Phase::Placement { .. }, [Step::Ability(ability)]) if self.turn().is_some() => {
                self.ability_targets(*ability)
            }
            (_, path) => self
                .turn()
                .map_or_else(Vec::new, |turn| self.placement_path(path, turn)),
        }
    }
}

impl LegalActions for CockpitView {
    type Action = Action;

    /// Every legal action. Dice showing the same value are interchangeable, so placements,
    /// set-asides and ability targets name only one die per value; to act on a particular die
    /// use [`CockpitView::placements_for`] or walk [`ActionTree::options`] from it.
    fn legal_actions(&self) -> Vec<Action> {
        all_actions(self)
    }
}
