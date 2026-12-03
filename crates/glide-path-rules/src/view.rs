//! What one pilot sees, and the actions offered to them one choice at a time.

use std::fmt;

use serde::{Deserialize, Serialize};
use tabletop_core::LegalActions;
use tabletop_core::choice::{ActionTree, Choice, all_actions};

use crate::abilities::{Abilities, AbilityId, AbilityUse};
use crate::flight::{Descent, Route, Weather};
use crate::game::{Action, GlidePath, Phase, Window};
use crate::modules::{Modules, Source, Trainee};
use crate::outcome::{Outcome, RuleError};
use crate::panel::{Panel, focused};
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
    /// Focus tokens.
    pub focus: u8,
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
            focus: core.focus,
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

    /// Whether this pilot may put `value` from `source` on `slot`.
    fn allows(&self, value: u8, slot: SlotId, source: Source) -> bool {
        self.panel.check(self.me, value, slot).is_ok()
            && self.modules.check(self.me, value, slot, source).is_ok()
    }

    /// The outcome, once the game is over.
    #[must_use]
    pub const fn outcome(&self) -> Option<&Outcome> {
        match &self.phase {
            Phase::Finished(outcome) => Some(outcome),
            _ => None,
        }
    }

    /// The Focus adjustments that make `die` legal on `slot`, smallest first.
    fn focus_options(&self, die: Die, slot: SlotId) -> Vec<i8> {
        if slot.station == StationKind::Training {
            return Vec::new();
        }
        let tokens = i8::try_from(self.focus).unwrap_or(i8::MAX);
        (-tokens..=tokens)
            .filter(|focus| {
                focused(die.value, *focus, self.focus)
                    .is_ok_and(|value| self.allows(value, slot, Source::Die))
            })
            .collect()
    }

    /// The slots `die` can go on (with some Focus), then the Training slot if it can train.
    fn slots_for(&self, die: Die) -> Vec<SlotId> {
        let mut slots: Vec<SlotId> = self
            .panel
            .slots
            .iter()
            .map(|s| s.id)
            .filter(|slot| !self.focus_options(die, *slot).is_empty())
            .collect();
        if !self.token_slots(die).is_empty() {
            slots.push(Trainee::slot(self.me));
        }
        slots
    }

    /// Where the next trainee token could go if `die` goes on the Training slot (none if it
    /// cannot train).
    fn token_slots(&self, die: Die) -> Vec<SlotId> {
        let token = self
            .modules
            .trainee
            .as_ref()
            .and_then(|t| t.next_for(self.me));
        let Some(token) = token else {
            return Vec::new();
        };
        if !self.allows(die.value, Trainee::slot(self.me), Source::Die) {
            return Vec::new();
        }
        self.panel
            .slots
            .iter()
            .map(|s| s.id)
            .filter(|slot| self.allows(token, *slot, Source::Token))
            .collect()
    }

    /// Whether `slot` is out of action because of an active fault.
    #[must_use]
    pub fn disabled(&self, slot: SlotId) -> bool {
        self.modules.disabled(slot)
    }

    /// Why this pilot may not put `value` on `slot`, if they may not.
    ///
    /// # Errors
    ///
    /// Returns the reason.
    pub fn check(&self, value: u8, slot: SlotId) -> Result<(), RuleError> {
        self.panel.check(self.me, value, slot)?;
        self.modules.check(self.me, value, slot, Source::Die)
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

    /// How this pilot may place now: `Some(false)` on their turn, `Some(true)` for a
    /// Cross-Check (Comms only), `None` if not at all.
    fn placing(&self) -> Option<bool> {
        match &self.phase {
            Phase::Placement { active, .. } if *active == self.me => Some(false),
            Phase::Window {
                window: Window::CrossCheck { .. },
                waiting,
            } if waiting.contains(&self.me) => Some(true),
            _ => None,
        }
    }

    /// The slots `die` can go on now (with some Focus), then the Training slot if it can
    /// train.
    fn slots_now(&self, die: Die, comms_only: bool) -> Vec<SlotId> {
        let mut slots = self.slots_for(die);
        if comms_only {
            slots.retain(|slot| slot.station == StationKind::Comms);
        }
        slots
    }

    fn placement_options(&self, retried: bool, comms_only: bool) -> Vec<Choice<Step, Action>> {
        let mut options: Vec<_> = self
            .distinct_dice()
            .into_iter()
            .filter(|die| !self.slots_now(*die, comms_only).is_empty())
            .map(|die| Choice::More(Step::Die(die)))
            .collect();
        if comms_only {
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
        if available(AbilityId::SteadyHands) && self.panel.pair(StationKind::Attitude).is_none() {
            options.push(Choice::Done(
                Step::Ability(AbilityId::SteadyHands),
                Action::UseAbility(AbilityUse::SteadyHands),
            ));
        }
        if available(AbilityId::FeatheredThrottle)
            && self.panel.pair(StationKind::Thrust).is_none()
            && !self.descent.is_final()
            && !self.modules.engine_out
        {
            options.push(Choice::Done(
                Step::Ability(AbilityId::FeatheredThrottle),
                Action::UseAbility(AbilityUse::FeatheredThrottle),
            ));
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
        slot.station == StationKind::Comms && self.abilities.has(AbilityId::TowerLiaison)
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
        let Ok(value) = focused(die.value, focus, self.focus) else {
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

    fn slot_options(&self, die: Die, comms_only: bool) -> Vec<Choice<Step, Action>> {
        self.slots_now(die, comms_only)
            .into_iter()
            .map(|slot| {
                if slot.station == StationKind::Training || self.focus > 0 {
                    Choice::More(Step::Slot(slot))
                } else {
                    self.finish(die, slot, 0, Step::Slot(slot))
                }
            })
            .collect()
    }

    fn token_options(&self, die: Die) -> Vec<Choice<Step, Action>> {
        self.token_slots(die)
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
    fn placement_path(&self, path: &[Step], comms_only: bool) -> Vec<Choice<Step, Action>> {
        let die = match path.first() {
            Some(Step::Die(die)) if self.hand.contains(die) => *die,
            _ => return Vec::new(),
        };
        match path.get(1..).unwrap_or_default() {
            [] => self.slot_options(die, comms_only),
            [Step::Slot(slot)] if !self.slots_now(die, comms_only).contains(slot) => Vec::new(),
            [Step::Slot(slot)] if slot.station == StationKind::Training => self.token_options(die),
            [Step::Slot(slot)] if self.focus > 0 => self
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
            (Phase::Placement { retried, .. }, []) if self.placing().is_some() => {
                self.placement_options(*retried, false)
            }
            (Phase::Window { .. }, []) if self.placing().is_some() => {
                self.placement_options(false, true)
            }
            (Phase::Placement { .. }, [Step::Ability(ability)]) if self.placing().is_some() => {
                self.ability_targets(*ability)
            }
            (_, path) => self
                .placing()
                .map_or_else(Vec::new, |comms_only| self.placement_path(path, comms_only)),
        }
    }
}

impl LegalActions for CockpitView {
    type Action = Action;

    fn legal_actions(&self) -> Vec<Action> {
        all_actions(self)
    }
}
