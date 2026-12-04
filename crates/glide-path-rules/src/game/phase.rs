//! What the game waits for, and what players do.

use serde::{Deserialize, Serialize};

use crate::abilities::{AbilityId, AbilityUse};
use crate::modules::FaultId;
use crate::outcome::Outcome;
use crate::types::{DieId, Seat, SlotId};

/// What the game is waiting for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    /// The crew may talk; each pilot confirms they are ready.
    Briefing {
        /// Pilots who are ready.
        ready: Vec<Seat>,
    },
    /// Engine Out: each pilot sets one die aside for the round.
    SetAside {
        /// Who places first once both have.
        next: Seat,
        /// Pilots who did.
        done: Vec<Seat>,
    },
    /// Pilots take turns placing dice.
    Placement {
        /// Whose turn it is.
        active: Seat,
        /// The active pilot already spent a Retry token this turn.
        retried: bool,
    },
    /// A pilot may react out of turn (an ability allows it).
    Window {
        /// What may be done.
        window: Window,
        /// Who may still react.
        waiting: Vec<Seat>,
    },
    /// After a Retry token: each pilot chooses dice to reroll.
    Reroll {
        /// Whose turn it is once both have rerolled.
        next: Seat,
        /// Pilots who chose.
        done: Vec<Seat>,
    },
    /// The game is over.
    Finished(Outcome),
}

/// A chance to react out of turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Window {
    /// Cross-Check: after `by` placed on Gear or Flaps, the partner may place a die on Comms.
    CrossCheck {
        /// Who placed on Gear or Flaps; their turn goes on afterwards.
        by: Seat,
    },
    /// Calm Voice: either pilot may cancel the fault just revealed.
    CalmVoice {
        /// The fault.
        fault: FaultId,
        /// Who places first this round.
        first: Seat,
    },
}

impl Window {
    /// The ability that opened it.
    #[must_use]
    pub const fn ability(self) -> AbilityId {
        match self {
            Self::CrossCheck { .. } => AbilityId::CrossCheck,
            Self::CalmVoice { .. } => AbilityId::CalmVoice,
        }
    }
}

/// An input from a pilot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    /// End the Briefing (both pilots).
    Ready,
    /// Place a die, changing its value by `focus` with Focus tokens (`|focus|` tokens).
    PlaceDie {
        /// Which die.
        die: DieId,
        /// Where.
        slot: SlotId,
        /// Net Focus adjustment.
        focus: i8,
    },
    /// Tower Liaison: place a die on Comms that clears traffic `value` segments ahead (one
    /// further than usual).
    PlaceFar {
        /// Which die.
        die: DieId,
        /// The Comms slot.
        slot: SlotId,
        /// Net Focus adjustment.
        focus: i8,
    },
    /// Trainee: put a die on your Training slot, then the next trainee token on `token_slot`.
    Train {
        /// The die for the Training slot.
        die: DieId,
        /// Where the token goes.
        token_slot: SlotId,
    },
    /// Spend a Retry token (the active pilot, before placing).
    SpendRetry,
    /// Reroll these dice (each pilot, after a Retry token; may be empty).
    SubmitReroll {
        /// The dice to reroll.
        dice: Vec<DieId>,
    },
    /// Engine Out: set this die aside for the round (each pilot).
    SetAside {
        /// The die.
        die: DieId,
    },
    /// Use a special ability.
    UseAbility(AbilityUse),
    /// Decline to react in a window.
    Pass,
}
