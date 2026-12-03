//! What one pilot sees, and the actions offered to them one choice at a time.

use std::fmt;

use serde::{Deserialize, Serialize};
use tabletop_core::LegalActions;
use tabletop_core::choice::{ActionTree, Choice, all_actions};

use crate::flight::{Descent, Route, Weather};
use crate::game::{Action, GlidePath, Phase};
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

    fn placement_options(&self, retried: bool) -> Vec<Choice<Step, Action>> {
        let mut options: Vec<_> = self
            .distinct_dice()
            .into_iter()
            .filter(|die| !self.slots_for(*die).is_empty())
            .map(|die| Choice::More(Step::Die(die)))
            .collect();
        if self.retry > 0 && !retried {
            options.push(Choice::Done(Step::SpendRetry, Action::SpendRetry));
        }
        options
    }

    fn slot_options(&self, die: Die) -> Vec<Choice<Step, Action>> {
        self.slots_for(die)
            .into_iter()
            .map(|slot| {
                if slot.station == StationKind::Training {
                    Choice::More(Step::Slot(slot))
                } else if self.focus == 0 {
                    Choice::Done(
                        Step::Slot(slot),
                        Action::PlaceDie {
                            die: die.id,
                            slot,
                            focus: 0,
                        },
                    )
                } else {
                    Choice::More(Step::Slot(slot))
                }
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
    /// Spend a Retry token.
    SpendRetry,
    /// Reroll these dice.
    Reroll(Vec<DieId>),
    /// Put the trainee token here.
    Token(SlotId),
    /// Set this die aside (Engine Out).
    SetAside(Die),
}

impl fmt::Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ready => f.write_str("ready"),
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
            Self::SetAside(die) => write!(f, "set aside a {}", die.value),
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
            (Phase::Placement { active, retried }, []) if *active == self.me => {
                self.placement_options(*retried)
            }
            (Phase::Placement { active, .. }, [Step::Die(die)])
                if *active == self.me && self.hand.contains(die) =>
            {
                self.slot_options(*die)
            }
            (Phase::Placement { active, .. }, [Step::Die(die), Step::Slot(slot)])
                if *active == self.me
                    && self.hand.contains(die)
                    && slot.station == StationKind::Training =>
            {
                self.token_slots(*die)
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
            (Phase::Placement { active, .. }, [Step::Die(die), Step::Slot(slot)])
                if *active == self.me && self.hand.contains(die) && self.focus > 0 =>
            {
                self.focus_options(*die, *slot)
                    .into_iter()
                    .map(|focus| {
                        Choice::Done(
                            Step::Focus(focus),
                            Action::PlaceDie {
                                die: die.id,
                                slot: *slot,
                                focus,
                            },
                        )
                    })
                    .collect()
            }
            _ => Vec::new(),
        }
    }
}

impl LegalActions for CockpitView {
    type Action = Action;

    fn legal_actions(&self) -> Vec<Action> {
        all_actions(self)
    }
}
