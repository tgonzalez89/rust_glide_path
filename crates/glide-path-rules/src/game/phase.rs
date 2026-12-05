//! What the game waits for, and what players do.

use serde::{Deserialize, Serialize};

use crate::abilities::{AbilityId, AbilityUse};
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
    /// Pilots take turns placing dice.
    Placement {
        /// Whose turn it is.
        active: Seat,
        /// The active pilot already spent a Retry token this turn.
        retried: bool,
    },
    /// No die currently fits; pilots may use an ability or decline.
    Stalled {
        /// Preferred turn order if an ability makes placement possible.
        order: [Seat; 2],
        /// Whether the first pilot already spent a Retry.
        retried: bool,
        /// Pilots who declined.
        passed: Vec<Seat>,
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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Window {
    /// The co-pilot must place the newly rolled Traffic die.
    Synchronisation {
        /// Whose turn follows this placement.
        by: Seat,
        /// The rolled Traffic value.
        value: u8,
    },
    /// The other pilot must select a die to exchange.
    WorkingTogether {
        /// The pilot who offered a die.
        by: Seat,
        /// The offered die's identity.
        die: DieId,
        /// The offered face, visible to the other player.
        value: u8,
        /// The interrupted phase.
        resume: Resume,
    },
}

impl Window {
    /// The ability that opened it.
    #[must_use]
    pub const fn ability(&self) -> AbilityId {
        match self {
            Self::Synchronisation { .. } => AbilityId::Synchronisation,
            Self::WorkingTogether { .. } => AbilityId::WorkingTogether,
        }
    }
}

/// A phase interrupted by Working Together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Resume {
    /// Return to a placement turn.
    Placement {
        /// Active pilot.
        active: Seat,
        /// Whether that pilot has spent a Retry.
        retried: bool,
    },
    /// Return to the opportunity to use abilities before ending the round.
    Stalled {
        /// Preferred turn order.
        order: [Seat; 2],
        /// Whether the first pilot has spent a Retry.
        retried: bool,
    },
    /// Return to a Retry.
    Reroll {
        /// Pilot whose turn follows.
        next: Seat,
        /// Pilots who have already submitted.
        done: Vec<Seat>,
    },
    /// Return to placing the Traffic die.
    Synchronisation {
        /// The pilot whose turn precedes the die.
        by: Seat,
        /// The rolled Traffic value.
        value: u8,
    },
}

impl Resume {
    pub(super) fn restore(self) -> Phase {
        match self {
            Self::Placement { active, retried } => Phase::Placement { active, retried },
            Self::Stalled { order, retried } => Phase::Stalled {
                order,
                retried,
                passed: Vec::new(),
            },
            Self::Reroll { next, done } => Phase::Reroll { next, done },
            Self::Synchronisation { by, value } => Phase::Window {
                window: Window::Synchronisation { by, value },
                waiting: vec![Seat::FirstOfficer],
            },
        }
    }
}

/// An input from a pilot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    /// End the Briefing (both pilots).
    Ready,
    /// Decline using an ability when no die can be placed.
    DeclineAbility,
    /// Place a die, changing its value by `focus` with Focus tokens (`|focus|` tokens).
    PlaceDie {
        /// Which die.
        die: DieId,
        /// Where.
        slot: SlotId,
        /// Net Focus adjustment.
        focus: i8,
    },
    /// Place the extra Traffic die granted by Synchronisation.
    PlaceTraffic {
        /// Where to place it.
        slot: SlotId,
        /// Focus adjustment.
        focus: i8,
    },
    /// Select a die to exchange with the other pilot.
    ExchangeDie {
        /// The responding pilot's die.
        die: DieId,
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
    /// Use a special ability.
    UseAbility(AbilityUse),
}
