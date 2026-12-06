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
use crate::panel::Panel;
use crate::placing::Placing;
use crate::tuning::Tuning;
use crate::types::{Die, DieId, Seat, SlotId, StationKind};

/// One pilot's view: everything public, plus their own dice. The partner's dice show as a
/// count, except the die they offer through Working Together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CockpitView {
    /// Scenario identifier, used to select its presentation.
    #[serde(default)]
    pub scenario_id: String,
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
    /// Retry tokens in the general supply.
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
            scenario_id: core.scenario_id.clone(),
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

    /// The slots this pilot may put `die` on during their turn.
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

    /// Every complete placement of `die` this pilot may make now (each slot and Focus,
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
        self.tuning.focus_capacity
    }

    /// Whether `slot` is out of action because of an active fault.
    #[must_use]
    pub fn disabled(&self, slot: SlotId) -> bool {
        self.modules.disabled(slot)
    }

    /// Why this pilot may not put a die showing `value` on `slot`, if they may not. Only the
    /// slot's own rules: it ignores Focus, whose turn it is and that Training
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
        let before_first = self
            .descent
            .step()
            .is_some_and(|step| step.first == self.me)
            && self.hand.len() + usize::from(self.reserve)
                == usize::from(self.tuning.dice_per_seat);
        for ability in [
            AbilityId::Anticipation,
            AbilityId::Adaptation,
            AbilityId::WorkingTogether,
        ] {
            let timing = match ability {
                AbilityId::Anticipation => before_first,
                AbilityId::Adaptation => true,
                AbilityId::WorkingTogether => self.partner_dice > 0,
                _ => false,
            };
            if available(ability) && timing && !self.hand.is_empty() {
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
                    AbilityId::Anticipation => AbilityUse::Anticipation { die: die.id },
                    AbilityId::Adaptation => AbilityUse::Adaptation { die: die.id },
                    AbilityId::WorkingTogether => AbilityUse::WorkingTogether { die: die.id },
                    _ => return None,
                };
                Some(Choice::Done(Step::Die(die), Action::UseAbility(using)))
            })
            .collect()
    }

    fn traffic_options(&self, value: u8, waiting: &[Seat]) -> Vec<Choice<Step, Action>> {
        let mut options: Vec<_> = if waiting.contains(&self.me) {
            self.panel
                .slots
                .iter()
                .filter(|slot| {
                    !self
                        .placing_rules()
                        .traffic_focus_choices(value, slot.id)
                        .is_empty()
                })
                .map(|slot| {
                    if self.focus_tokens > 0 {
                        Choice::More(Step::Slot(slot.id))
                    } else {
                        Choice::Done(
                            Step::Slot(slot.id),
                            Action::PlaceTraffic {
                                slot: slot.id,
                                focus: 0,
                            },
                        )
                    }
                })
                .collect()
        } else {
            Vec::new()
        };
        options.extend(self.ability_options());
        options
    }

    fn focus_options(&self, die: Die, slot: SlotId) -> Vec<i8> {
        self.placing_rules().focus_choices(self.me, die, slot)
    }

    fn finish(die: Die, slot: SlotId, focus: i8, step: Step) -> Choice<Step, Action> {
        Choice::Done(
            step,
            Action::PlaceDie {
                die: die.id,
                slot,
                focus,
            },
        )
    }

    fn slot_options(&self, die: Die, turn: Turn) -> Vec<Choice<Step, Action>> {
        self.targets_of(die, turn)
            .into_iter()
            .map(|slot| {
                if slot.station == StationKind::Training || self.focus_tokens > 0 {
                    Choice::More(Step::Slot(slot))
                } else {
                    Self::finish(die, slot, 0, Step::Slot(slot))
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

    /// The placement choices after `path` (a die, a slot, Focus).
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
                .map(|focus| Self::finish(die, *slot, focus, Step::Focus(focus)))
                .collect(),
            _ => Vec::new(),
        }
    }
}

/// How a pilot may place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Turn {
    Own,
}

impl Turn {
    fn allows(self, slot: SlotId) -> bool {
        let _ = slot;
        self == Self::Own
    }
}

/// One decision while building an action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// End the Briefing.
    Ready,
    /// Decline an ability when no die fits.
    DeclineAbility,
    /// Use this die.
    Die(Die),
    /// On this slot.
    Slot(SlotId),
    /// Changing it with this much Focus.
    Focus(i8),
    /// Spend a Retry token.
    SpendRetry,
    /// Reroll these dice.
    Reroll(Vec<DieId>),
    /// Put the trainee token here.
    Token(SlotId),
    /// Use this ability.
    Ability(AbilityId),
}

impl fmt::Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ready => f.write_str("ready"),
            Self::DeclineAbility => f.write_str("end round without using an ability"),
            Self::Die(die) => write!(f, "die {}...", die.value),
            Self::Slot(slot) => write!(f, "on {slot}"),
            Self::Focus(0) => f.write_str("no Focus"),
            Self::Focus(focus) => write!(f, "Focus {focus:+}"),
            Self::SpendRetry => f.write_str("spend a Retry token"),
            Self::Reroll(dice) if dice.is_empty() => f.write_str("keep all dice"),
            Self::Reroll(dice) => {
                let dice: Vec<String> = dice.iter().map(ToString::to_string).collect();
                write!(f, "reroll {}", dice.join(", "))
            }
            Self::Token(slot) => write!(f, "trainee token on {slot}"),
            Self::Ability(ability) => write!(f, "use {ability}"),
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
            (Phase::Stalled { passed, .. }, []) if !passed.contains(&self.me) => {
                let mut options = self.ability_options();
                if !options.is_empty() {
                    options.push(Choice::Done(Step::DeclineAbility, Action::DeclineAbility));
                }
                options
            }
            (Phase::Reroll { done, .. }, []) => {
                let mut options = if done.contains(&self.me) {
                    Vec::new()
                } else {
                    self.reroll_options()
                };
                options.extend(self.ability_options());
                options
            }
            (
                Phase::Window {
                    window: Window::WorkingTogether { .. },
                    waiting,
                },
                [],
            ) if waiting.contains(&self.me) => self
                .distinct_dice()
                .into_iter()
                .map(|die| Choice::Done(Step::Die(die), Action::ExchangeDie { die: die.id }))
                .collect(),
            (
                Phase::Window {
                    window: Window::Synchronisation { value, .. },
                    waiting,
                },
                [],
            ) => self.traffic_options(*value, waiting),
            (
                Phase::Window {
                    window: Window::Synchronisation { value, .. },
                    waiting,
                },
                [Step::Slot(slot)],
            ) if waiting.contains(&self.me) => self
                .placing_rules()
                .traffic_focus_choices(*value, *slot)
                .into_iter()
                .map(|focus| {
                    Choice::Done(
                        Step::Focus(focus),
                        Action::PlaceTraffic { slot: *slot, focus },
                    )
                })
                .collect(),
            (Phase::Placement { retried, .. }, []) if self.turn().is_some() => {
                self.placement_options(*retried, Turn::Own)
            }
            (Phase::Placement { .. }, []) => self.ability_options(),
            (
                Phase::Placement { .. }
                | Phase::Stalled { .. }
                | Phase::Reroll { .. }
                | Phase::Window {
                    window: Window::Synchronisation { .. },
                    ..
                },
                [Step::Ability(ability)],
            ) if !matches!(&self.phase, Phase::Stalled { passed, .. } if passed.contains(&self.me))
                && self.ability_options().iter().any(
                    |choice| matches!(choice, Choice::More(Step::Ability(id)) if id == ability),
                ) =>
            {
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
    /// and ability targets name only one die per value; to act on a particular die
    /// use [`CockpitView::placements_for`] or walk [`ActionTree::options`] from it.
    fn legal_actions(&self) -> Vec<Action> {
        all_actions(self)
    }
}
