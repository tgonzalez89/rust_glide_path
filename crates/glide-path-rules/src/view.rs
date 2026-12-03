//! What one pilot sees, and the actions offered to them one choice at a time.

use std::fmt;

use serde::{Deserialize, Serialize};
use tabletop_core::LegalActions;
use tabletop_core::choice::{ActionTree, Choice, all_actions};

use crate::flight::{Descent, Route};
use crate::game::{Action, GlidePath, Phase};
use crate::outcome::Outcome;
use crate::panel::{Panel, focused};
use crate::tuning::Tuning;
use crate::types::{Die, DieId, Seat, SlotId};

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
            tuning: core.tuning.clone(),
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

    /// The Focus adjustments that make `die` legal on `slot`, smallest first.
    fn focus_options(&self, die: Die, slot: SlotId) -> Vec<i8> {
        let tokens = i8::try_from(self.focus).unwrap_or(i8::MAX);
        (-tokens..=tokens)
            .filter(|focus| {
                focused(die.value, *focus, self.focus)
                    .is_ok_and(|value| self.panel.check(self.me, value, slot).is_ok())
            })
            .collect()
    }

    /// The slots `die` can go on (with some Focus).
    fn slots_for(&self, die: Die) -> Vec<SlotId> {
        self.panel
            .slots
            .iter()
            .map(|s| s.id)
            .filter(|slot| !self.focus_options(die, *slot).is_empty())
            .collect()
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
                if self.focus == 0 {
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
            (Phase::Placement { active, retried }, []) if *active == self.me => {
                self.placement_options(*retried)
            }
            (Phase::Placement { active, .. }, [Step::Die(die)])
                if *active == self.me && self.hand.contains(die) =>
            {
                self.slot_options(*die)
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
