//! Special abilities (rules §7): which are in play and what is used up. Shared by the crew,
//! public to both pilots.

use std::fmt;

use rand::RngExt;
use serde::{Deserialize, Serialize};
use tabletop_core::GameRng;

use crate::flight::Descent;
use crate::modules::Modules;
use crate::panel::Panel;
use crate::types::{DieId, Seat, StationKind};

/// A special ability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum AbilityId {
    /// A1, once per round: the next Attitude changes the tilt by 1 less.
    SteadyHands,
    /// A2, once per game per pilot: reroll one of your dice.
    SecondLook,
    /// A3, once per game: turn one of your dice to its opposite face.
    MirrorImage,
    /// A4, passive: a Comms die may reach one segment further.
    TowerLiaison,
    /// A5, passive: Focus holds one more token, and the crew starts with one.
    SpareThermos,
    /// A6, once per round: Thrust dice differing by exactly 1 may advance one segment less.
    FeatheredThrottle,
    /// A7, once per round: after a die on Gear or Flaps, the partner may place on Comms.
    CrossCheck,
    /// A8, once per game: cancel a fault as it is revealed.
    CalmVoice,
}

/// Where an ability stands for a pilot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbilityState {
    /// Always in effect (Tower Liaison, Spare Thermos).
    Passive,
    /// Used, waiting for its pair to resolve this round (Steady Hands, Feathered Throttle).
    Armed,
    /// May be used.
    Ready,
    /// Used up (this round, this game, or by this pilot).
    Used,
}

impl AbilityId {
    /// Whether it is always in effect rather than used.
    #[must_use]
    pub const fn is_passive(self) -> bool {
        matches!(self, Self::TowerLiaison | Self::SpareThermos)
    }

    /// Every ability, in rules order.
    pub const ALL: [Self; 8] = [
        Self::SteadyHands,
        Self::SecondLook,
        Self::MirrorImage,
        Self::TowerLiaison,
        Self::SpareThermos,
        Self::FeatheredThrottle,
        Self::CrossCheck,
        Self::CalmVoice,
    ];

    /// The name shown to players.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::SteadyHands => "Steady Hands",
            Self::SecondLook => "Second Look",
            Self::MirrorImage => "Mirror Image",
            Self::TowerLiaison => "Tower Liaison",
            Self::SpareThermos => "Spare Thermos",
            Self::FeatheredThrottle => "Feathered Throttle",
            Self::CrossCheck => "Cross-Check",
            Self::CalmVoice => "Calm Voice",
        }
    }

    /// What it does, in a line.
    #[must_use]
    pub const fn summary(self) -> &'static str {
        match self {
            Self::SteadyHands => "once per round: the next Attitude tilts 1 less",
            Self::SecondLook => "once per game each: reroll one of your dice",
            Self::MirrorImage => "once per game: turn a die to its opposite face (7 - value)",
            Self::TowerLiaison => "Comms may clear traffic one segment further",
            Self::SpareThermos => "Focus holds 4 tokens; start with 1",
            Self::FeatheredThrottle => {
                "once per round: Thrust dice 1 apart may advance one segment less"
            }
            Self::CrossCheck => "once per round: after Gear or Flaps, the partner may use Comms",
            Self::CalmVoice => "once per game: cancel a fault as it is revealed",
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
    /// Steady Hands, for this round's Attitude.
    SteadyHands,
    /// Second Look on this die.
    SecondLook {
        /// The die to reroll.
        die: DieId,
    },
    /// Mirror Image on this die.
    MirrorImage {
        /// The die to turn.
        die: DieId,
    },
    /// Feathered Throttle, for this round's Thrust.
    FeatheredThrottle,
    /// Calm Voice on the fault just revealed.
    CalmVoice,
}

impl AbilityUse {
    /// The ability used.
    #[must_use]
    pub const fn ability(self) -> AbilityId {
        match self {
            Self::SteadyHands => AbilityId::SteadyHands,
            Self::SecondLook { .. } => AbilityId::SecondLook,
            Self::MirrorImage { .. } => AbilityId::MirrorImage,
            Self::FeatheredThrottle => AbilityId::FeatheredThrottle,
            Self::CalmVoice => AbilityId::CalmVoice,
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
    /// Once-per-game abilities used.
    pub used: Vec<AbilityId>,
    /// Pilots who used Second Look.
    pub second_look: Vec<Seat>,
    /// Abilities waiting for their moment this round (Steady Hands, Feathered Throttle).
    pub armed: Vec<AbilityId>,
}

impl Abilities {
    /// `count` abilities: the `chosen` ones first, then random others.
    pub(crate) fn deal(count: u8, chosen: &[AbilityId], rng: &mut GameRng) -> Self {
        let count = usize::from(count);
        let mut in_play: Vec<AbilityId> = Vec::new();
        for ability in chosen {
            if in_play.len() < count && !in_play.contains(ability) {
                in_play.push(*ability);
            }
        }
        while in_play.len() < count {
            let rest: Vec<AbilityId> = AbilityId::ALL
                .into_iter()
                .filter(|a| !in_play.contains(a))
                .collect();
            if rest.is_empty() {
                break;
            }
            let pick = rng.random_range(0..rest.len());
            if let Some(ability) = rest.get(pick) {
                in_play.push(*ability);
            }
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

    /// Whether `seat` may use `ability` now (in play and not used up).
    #[must_use]
    pub fn available(&self, ability: AbilityId, seat: Seat) -> bool {
        if !self.has(ability) {
            return false;
        }
        match ability {
            AbilityId::SteadyHands | AbilityId::FeatheredThrottle | AbilityId::CrossCheck => {
                !self.used_this_round.contains(&ability)
            }
            AbilityId::SecondLook => !self.second_look.contains(&seat),
            AbilityId::MirrorImage | AbilityId::CalmVoice => !self.used.contains(&ability),
            AbilityId::TowerLiaison | AbilityId::SpareThermos => false,
        }
    }

    /// Where `ability` stands for `seat`, if it is in play.
    #[must_use]
    pub fn state(&self, ability: AbilityId, seat: Seat) -> Option<AbilityState> {
        if !self.has(ability) {
            return None;
        }
        Some(if ability.is_passive() {
            AbilityState::Passive
        } else if self.armed.contains(&ability) {
            AbilityState::Armed
        } else if self.available(ability, seat) {
            AbilityState::Ready
        } else {
            AbilityState::Used
        })
    }

    /// Whether `seat` may arm `ability` now: Steady Hands before Attitude resolves, Feathered
    /// Throttle before Thrust resolves outside the final round and with the engines running.
    pub(crate) fn can_arm(
        &self,
        ability: AbilityId,
        seat: Seat,
        panel: &Panel,
        descent: &Descent,
        modules: &Modules,
    ) -> bool {
        self.available(ability, seat)
            && match ability {
                AbilityId::SteadyHands => panel.pair(StationKind::Attitude).is_none(),
                AbilityId::FeatheredThrottle => {
                    panel.pair(StationKind::Thrust).is_none()
                        && !descent.is_final()
                        && !modules.engine_out
                }
                _ => false,
            }
    }

    /// Record that `seat` used `ability`.
    pub(crate) fn spend(&mut self, ability: AbilityId, seat: Seat) {
        match ability {
            AbilityId::SteadyHands | AbilityId::FeatheredThrottle | AbilityId::CrossCheck => {
                self.used_this_round.push(ability);
            }
            AbilityId::SecondLook => self.second_look.push(seat),
            AbilityId::MirrorImage | AbilityId::CalmVoice => self.used.push(ability),
            AbilityId::TowerLiaison | AbilityId::SpareThermos => {}
        }
    }

    /// Take `ability` off the armed list; `true` if it was armed.
    pub(crate) fn disarm(&mut self, ability: AbilityId) -> bool {
        let armed = self.armed.contains(&ability);
        self.armed.retain(|a| *a != ability);
        armed
    }

    /// A new round: once-per-round abilities come back.
    pub(crate) fn new_round(&mut self) {
        self.used_this_round.clear();
        self.armed.clear();
    }
}

#[cfg(test)]
mod tests {
    use rand::SeedableRng;

    use super::*;

    #[test]
    fn chosen_abilities_come_first_and_the_rest_is_random() {
        let mut rng = GameRng::seed_from_u64(1);
        let dealt = Abilities::deal(2, &[AbilityId::CalmVoice, AbilityId::CalmVoice], &mut rng);
        assert_eq!(dealt.in_play.len(), 2);
        assert_eq!(dealt.in_play.first(), Some(&AbilityId::CalmVoice));
        assert_ne!(dealt.in_play.get(1), Some(&AbilityId::CalmVoice));
        assert_eq!(
            Abilities::deal(0, &[AbilityId::CrossCheck], &mut rng).in_play,
            vec![]
        );
    }

    #[test]
    fn uses_are_counted_per_round_game_and_pilot() {
        let mut abilities = Abilities {
            in_play: AbilityId::ALL.to_vec(),
            ..Abilities::default()
        };
        let cpt = Seat::Captain;
        let fo = Seat::FirstOfficer;
        abilities.spend(AbilityId::SecondLook, cpt);
        assert!(!abilities.available(AbilityId::SecondLook, cpt));
        assert!(abilities.available(AbilityId::SecondLook, fo));
        abilities.spend(AbilityId::SteadyHands, fo);
        abilities.spend(AbilityId::MirrorImage, fo);
        assert!(!abilities.available(AbilityId::SteadyHands, cpt));
        abilities.new_round();
        assert!(abilities.available(AbilityId::SteadyHands, cpt));
        assert!(!abilities.available(AbilityId::MirrorImage, cpt));
        assert!(!abilities.available(AbilityId::TowerLiaison, cpt));
    }
}
