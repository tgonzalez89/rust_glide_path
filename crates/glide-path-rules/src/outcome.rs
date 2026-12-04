//! Why actions are rejected, and how games end.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::abilities::AbilityId;
use crate::types::{DieId, SlotId};

/// Why an action was rejected.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RuleError {
    /// The action does not fit the current phase.
    #[error("that is not possible now")]
    NotNow,
    /// The seat already did this step.
    #[error("you already did that")]
    AlreadyDone,
    /// The die is not in the seat's hand.
    #[error("you do not have die {0}")]
    NoSuchDie(DieId),
    /// A die was named twice.
    #[error("die {0} is named twice")]
    DuplicateDie(DieId),
    /// The slot does not exist on this panel.
    #[error("there is no slot {0}")]
    NoSuchSlot(SlotId),
    /// The slot is blocked.
    #[error("{0} is blocked")]
    Blocked(SlotId),
    /// The slot already holds a die this round.
    #[error("{0} is taken")]
    Occupied(SlotId),
    /// The slot belongs to the other seat.
    #[error("{0} is not your slot")]
    NotYourSlot(SlotId),
    /// The value is not allowed on the slot.
    #[error("{slot} does not take a {value}")]
    ValueNotAllowed {
        /// The slot.
        slot: SlotId,
        /// The (Focus-adjusted) value.
        value: u8,
    },
    /// The slot's station must be filled in order.
    #[error("{0} must wait for the one before it")]
    OutOfOrder(SlotId),
    /// Not enough Focus tokens.
    #[error("not enough Focus tokens")]
    NotEnoughFocus,
    /// Focus would take the die below 1 or above 6.
    #[error("Focus cannot take a die below 1 or above 6")]
    FocusOutOfRange,
    /// Focus that changes nothing: the die fits the slot with fewer tokens.
    #[error("the die fits there with less Focus")]
    NeedlessFocus,
    /// The slot's rung is already completed.
    #[error("{0} is already completed")]
    Completed(SlotId),
    /// A die goes on the Training slot only together with a trainee token.
    #[error("the Training slot is used to place a trainee token")]
    TrainingNeedsToken,
    /// The die cannot go on the Training slot.
    #[error("the Training slot needs a die that differs from the next trainee token")]
    CannotTrain,
    /// The trainee token cannot go there.
    #[error("a trainee token cannot go on {0}")]
    TokenNotAllowed(SlotId),
    /// The ability is not in play or is used up.
    #[error("{0} is not available")]
    NotAvailable(AbilityId),
    /// Cross-Check only allows a die on Comms.
    #[error("Cross-Check only allows a die on Comms")]
    CommsOnly,
    /// No Retry token to spend.
    #[error("there is no Retry token")]
    NoRetry,
    /// A Retry token was already spent this turn.
    #[error("you already spent a Retry token this turn")]
    RetryAlreadySpent,
    /// The scenario cannot be played.
    #[error("bad scenario: {0}")]
    BadScenario(String),
    /// A bug in the rules.
    #[error("internal error: {0}")]
    Internal(&'static str),
}

/// How a game ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    /// The crew landed safely.
    Landed,
    /// The crew lost before or at the landing.
    Lost(LossReason),
    /// The plane reached the ground but the landing failed these conditions.
    RoughLanding(Vec<WinFailure>),
}

impl Outcome {
    /// Whether the crew won.
    #[must_use]
    pub const fn is_win(&self) -> bool {
        matches!(self, Self::Landed)
    }
}

impl fmt::Display for Outcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Landed => f.write_str("Landed safely!"),
            Self::Lost(reason) => write!(f, "Lost: {reason}"),
            Self::RoughLanding(failures) => {
                let failures: Vec<String> = failures.iter().map(ToString::to_string).collect();
                write!(f, "Rough landing: {}", failures.join("; "))
            }
        }
    }
}

/// Why the crew lost.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LossReason {
    /// The tilt went beyond the limit.
    Stall,
    /// The plane flew out of a segment that holds traffic.
    Collision,
    /// The plane flew past the runway.
    Overshoot,
    /// The plane left a segment outside its heading window.
    OffCourse,
    /// Attitude or Thrust was not filled by the end of a round.
    ControlsNeglected,
    /// The plane reached the ground before the runway.
    ShortLanding,
    /// The fuel ran out.
    OutOfFuel,
    /// A pilot left the game.
    CrewLeft,
}

impl fmt::Display for LossReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Stall => "the plane stalled (too much tilt)",
            Self::Collision => "collision with traffic",
            Self::Overshoot => "overshot the runway",
            Self::OffCourse => "off course (tilt outside the heading window)",
            Self::ControlsNeglected => "Attitude or Thrust was left empty",
            Self::ShortLanding => "landed short of the runway",
            Self::OutOfFuel => "out of fuel",
            Self::CrewLeft => "a pilot left the cockpit",
        })
    }
}

/// A landing condition that failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WinFailure {
    /// Traffic is left on the route.
    TrafficRemaining,
    /// Not every gear leg is down.
    GearNotDown,
    /// Not every flap stage is deployed.
    FlapsNotDeployed,
    /// The plane is not level.
    NotLevel {
        /// The tilt.
        tilt: i8,
    },
    /// The plane is too fast for its brakes.
    TooFast {
        /// The final speed.
        speed: u8,
        /// The brake rating.
        brakes: u8,
    },
    /// Trainee tokens are left on the board.
    TraineeTokensLeft {
        /// How many.
        count: usize,
    },
    /// Not every rung of the Icy Brake ladder is completed.
    IcyLadderIncomplete,
}

impl fmt::Display for WinFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TrafficRemaining => f.write_str("traffic is left on the route"),
            Self::GearNotDown => f.write_str("the gear is not fully down"),
            Self::FlapsNotDeployed => f.write_str("the flaps are not fully deployed"),
            Self::NotLevel { tilt } => write!(f, "the plane is not level (tilt {tilt})"),
            Self::TooFast { speed, brakes } => {
                write!(f, "too fast (speed {speed}, brakes {brakes})")
            }
            Self::TraineeTokensLeft { count } => write!(f, "{count} trainee tokens are left"),
            Self::IcyLadderIncomplete => f.write_str("the Icy Brake ladder is not complete"),
        }
    }
}
