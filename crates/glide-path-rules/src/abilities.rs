//! Special abilities shared by the crew.

use std::fmt;

use rand::RngExt;
use serde::{Deserialize, Serialize};
use tabletop_core::GameRng;

use crate::types::{DieId, Seat};

/// A special ability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum AbilityId {
    /// The first player can reroll a die before their first placement.
    Anticipation,
    /// Each player may flip one die once per game.
    Adaptation,
    /// Equal engine dice gain a Retry token.
    Mastery,
    /// Gear and Flaps together grant a traffic die.
    Synchronisation,
    /// The players exchange two die values.
    WorkingTogether,
    /// Equal Attitude dice gain a Focus token.
    Control,
}

/// Where an ability stands for a pilot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbilityState {
    /// An automatic ability.
    Passive,
    /// May be used.
    Ready,
    /// Used up.
    Used,
}

impl AbilityId {
    /// Every ability, in rules order.
    pub const ALL: [Self; 6] = [
        Self::Anticipation,
        Self::Adaptation,
        Self::Mastery,
        Self::Synchronisation,
        Self::WorkingTogether,
        Self::Control,
    ];

    /// Whether this ability takes effect automatically.
    #[must_use]
    pub const fn is_passive(self) -> bool {
        matches!(self, Self::Mastery | Self::Control)
    }

    /// The name shown to players.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Anticipation => "Anticipation",
            Self::Adaptation => "Adaptation",
            Self::Mastery => "Mastery",
            Self::Synchronisation => "Synchronisation",
            Self::WorkingTogether => "Working Together",
            Self::Control => "Control",
        }
    }

    /// What it does, in a line.
    #[must_use]
    pub const fn summary(self) -> &'static str {
        match self {
            Self::Anticipation => {
                "once per round, the first player may reroll one die before their first placement"
            }
            Self::Adaptation => "once per game each, turn an unplayed die to its opposite face",
            Self::Mastery => "equal Thrust dice gain a Retry token if one is available",
            Self::Synchronisation => {
                "once per round, Gear and Flaps dice grant an extra Traffic die"
            }
            Self::WorkingTogether => "once per round, exchange the values of two unplayed dice",
            Self::Control => "equal Attitude dice gain a Focus token",
        }
    }
}

impl fmt::Display for AbilityId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Using an ability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AbilityUse {
    /// Reroll this die.
    Anticipation {
        /// The die to reroll.
        die: DieId,
    },
    /// Turn this die over.
    Adaptation {
        /// The die to flip.
        die: DieId,
    },
    /// Offer this die for an exchange.
    WorkingTogether {
        /// The die to offer.
        die: DieId,
    },
}

impl AbilityUse {
    /// The ability used.
    #[must_use]
    pub const fn ability(self) -> AbilityId {
        match self {
            Self::Anticipation { .. } => AbilityId::Anticipation,
            Self::Adaptation { .. } => AbilityId::Adaptation,
            Self::WorkingTogether { .. } => AbilityId::WorkingTogether,
        }
    }
}

/// The abilities in play and what is used up.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Abilities {
    /// The abilities in play.
    pub in_play: Vec<AbilityId>,
    /// Once-per-round abilities used this round.
    pub used_this_round: Vec<AbilityId>,
    /// Pilots who have used Adaptation.
    pub adapted: Vec<Seat>,
}

impl Abilities {
    /// Deal chosen abilities first, then random others.
    pub(crate) fn deal(count: u8, chosen: &[AbilityId], rng: &mut GameRng) -> Self {
        let count = usize::from(count);
        let mut in_play = Vec::new();
        for ability in chosen {
            if in_play.len() < count && !in_play.contains(ability) {
                in_play.push(*ability);
            }
        }
        while in_play.len() < count {
            let mut rest: Vec<_> = AbilityId::ALL
                .into_iter()
                .filter(|a| !in_play.contains(a))
                .collect();
            if rest.is_empty() {
                break;
            }
            in_play.push(rest.swap_remove(rng.random_range(0..rest.len())));
        }
        Self {
            in_play,
            ..Self::default()
        }
    }

    /// Whether `ability` is in play.
    #[must_use]
    pub fn has(&self, ability: AbilityId) -> bool {
        self.in_play.contains(&ability)
    }

    /// Whether this ability remains available to `seat`.
    #[must_use]
    pub fn available(&self, ability: AbilityId, seat: Seat) -> bool {
        self.has(ability)
            && match ability {
                AbilityId::Anticipation
                | AbilityId::Synchronisation
                | AbilityId::WorkingTogether => !self.used_this_round.contains(&ability),
                AbilityId::Adaptation => !self.adapted.contains(&seat),
                AbilityId::Mastery | AbilityId::Control => false,
            }
    }

    /// Where `ability` stands for `seat`, if in play.
    #[must_use]
    pub fn state(&self, ability: AbilityId, seat: Seat) -> Option<AbilityState> {
        self.has(ability).then(|| {
            if ability.is_passive() {
                AbilityState::Passive
            } else if self.available(ability, seat) {
                AbilityState::Ready
            } else {
                AbilityState::Used
            }
        })
    }

    pub(crate) fn spend(&mut self, ability: AbilityId, seat: Seat) {
        match ability {
            AbilityId::Anticipation | AbilityId::Synchronisation | AbilityId::WorkingTogether => {
                self.used_this_round.push(ability);
            }
            AbilityId::Adaptation => self.adapted.push(seat),
            AbilityId::Mastery | AbilityId::Control => {}
        }
    }

    pub(crate) fn new_round(&mut self) {
        self.used_this_round.clear();
    }
}
