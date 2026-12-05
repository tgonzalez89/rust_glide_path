//! What happened, for front ends and logs.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::abilities::AbilityId;
use crate::modules::FaultId;
use crate::outcome::Outcome;
use crate::types::{Die, Seat, SlotId};

/// Something that happened in the game.
///
/// Events showing a pilot's unplaced dice ([`Event::reveals_hand`]) only go to that pilot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Event {
    /// A Briefing began: the crew may talk, then both confirm they are ready.
    BriefingStarted {
        /// Round number (from 1).
        round: u16,
        /// Altitude of this round's step.
        altitude: u16,
    },
    /// A pilot is ready.
    Ready {
        /// Who.
        seat: Seat,
    },
    /// A Retry token became available.
    RetryCollected,
    /// The Traffic die was rolled.
    TrafficRolled {
        /// The roll.
        roll: u8,
        /// Where a token was added (`None` if the supply was empty).
        segment: Option<usize>,
    },
    /// Synchronisation rolled the extra Traffic die.
    SynchronisationRolled {
        /// The rolled value.
        value: u8,
    },
    /// No legal space was available for the extra Traffic die.
    SynchronisationDiscarded,
    /// A pilot rolled their dice (only they see this).
    DiceRolled {
        /// Who.
        seat: Seat,
        /// The dice.
        dice: Vec<Die>,
    },
    /// Placement began.
    RoundStarted {
        /// Round number.
        round: u16,
        /// Who places first.
        first: Seat,
    },
    /// A Retry token was spent: both pilots may reroll.
    RetrySpent {
        /// Who spent it.
        seat: Seat,
    },
    /// A pilot rerolled dice (only they see the values).
    Rerolled {
        /// Who.
        seat: Seat,
        /// The rerolled dice, with their new values.
        dice: Vec<Die>,
    },
    /// A pilot rerolled this many dice (what the partner sees).
    RerollCount {
        /// Who.
        seat: Seat,
        /// How many.
        count: usize,
    },
    /// A die was placed.
    DiePlaced {
        /// Whose.
        seat: Seat,
        /// Where.
        slot: SlotId,
        /// Its value (after Focus).
        value: u8,
        /// The Focus adjustment spent.
        focus: i8,
    },
    /// Attitude resolved.
    TiltChanged {
        /// Before.
        from: i8,
        /// After.
        to: i8,
    },
    /// Thrust resolved.
    SpeedResolved {
        /// The speed.
        speed: u8,
        /// Segments to advance.
        advance: u8,
    },
    /// Thrust resolved in the final round.
    FinalSpeed {
        /// The speed.
        speed: u8,
    },
    /// The plane moved one segment.
    Advanced {
        /// From this segment.
        from: usize,
        /// To this one.
        to: usize,
    },
    /// Comms cleared a traffic token.
    TrafficCleared {
        /// Where.
        segment: usize,
    },
    /// A light came on (gear, flaps, brakes).
    Deployed {
        /// Which slot.
        slot: SlotId,
    },
    /// The drag thresholds changed.
    DragChanged {
        /// Low threshold.
        low: u8,
        /// High threshold.
        high: u8,
    },
    /// The brake rating changed.
    BrakesChanged {
        /// The new rating.
        rating: u8,
    },
    /// A Focus token was gained.
    FocusGained {
        /// Tokens now.
        total: u8,
    },
    /// The round ended and the plane descended.
    RoundEnded {
        /// The round that ended.
        round: u16,
    },
    /// The round starts at once: no Briefing (Radio Silence).
    BriefingSkipped {
        /// Round number.
        round: u16,
        /// Altitude of this round's step.
        altitude: u16,
    },
    /// A fault token was revealed (System Faults).
    FaultRevealed {
        /// Which.
        fault: FaultId,
    },
    /// A fault token was cleared.
    FaultCleared {
        /// Which.
        fault: FaultId,
    },
    /// A die had no effect: a fault disables its station.
    Disabled {
        /// Where it was placed.
        slot: SlotId,
    },
    /// The fuel gauge changed.
    FuelChanged {
        /// Fuel now.
        level: i16,
    },
    /// The Wind ring turned.
    DialTurned {
        /// Its position.
        position: usize,
        /// The speed modifier there.
        modifier: i8,
    },
    /// A rung of the Icy Brake ladder was completed.
    RungCompleted {
        /// Which rung (from 0).
        rung: usize,
    },
    /// A trainee token was taken and placed.
    TokenPlaced {
        /// By whom.
        seat: Seat,
        /// Where.
        slot: SlotId,
        /// Its value.
        value: u8,
    },
    /// A pilot took a die from the reserve (Low Visibility).
    ReserveDrawn {
        /// Who.
        seat: Seat,
    },
    /// Placement time ran out; unplaced dice are ignored (Timer).
    TimeUp,
    /// No more dice can be placed; the rest are ignored and the round ends.
    NoPlacement,
    /// The special abilities in play.
    AbilitiesDealt {
        /// Which.
        abilities: Vec<AbilityId>,
    },
    /// A pilot used an ability.
    AbilityUsed {
        /// Who.
        seat: Seat,
        /// Which.
        ability: AbilityId,
    },
    /// An automatic ability took effect.
    AbilityApplied {
        /// Which.
        ability: AbilityId,
    },
    /// A pilot turned a die to its opposite face (only they see the value).
    DieTurned {
        /// Who.
        seat: Seat,
        /// The die, with its new value.
        die: Die,
    },
    /// A pilot received a new value through Working Together (private to that pilot).
    DieExchanged {
        /// Whose die changed.
        seat: Seat,
        /// The die with its new value.
        die: Die,
    },
    /// An ability requires another choice.
    WindowOpened {
        /// The ability that allows it.
        ability: AbilityId,
        /// Who may react.
        seats: Vec<Seat>,
    },
    /// A pilot left the game.
    Left {
        /// Who.
        seat: Seat,
    },
    /// The game is over.
    GameOver(Outcome),
}

impl Event {
    /// The pilot whose unplaced dice this event shows, if any: only that pilot may see it.
    /// Front ends showing both pilots on one screen must not display it.
    #[must_use]
    pub const fn reveals_hand(&self) -> Option<Seat> {
        match self {
            Self::DiceRolled { seat, .. }
            | Self::Rerolled { seat, .. }
            | Self::DieTurned { seat, .. }
            | Self::DieExchanged { seat, .. } => Some(*seat),
            Self::BriefingStarted { .. }
            | Self::Ready { .. }
            | Self::RetryCollected
            | Self::TrafficRolled { .. }
            | Self::SynchronisationRolled { .. }
            | Self::SynchronisationDiscarded
            | Self::RoundStarted { .. }
            | Self::RetrySpent { .. }
            | Self::RerollCount { .. }
            | Self::DiePlaced { .. }
            | Self::TiltChanged { .. }
            | Self::SpeedResolved { .. }
            | Self::FinalSpeed { .. }
            | Self::Advanced { .. }
            | Self::TrafficCleared { .. }
            | Self::Deployed { .. }
            | Self::DragChanged { .. }
            | Self::BrakesChanged { .. }
            | Self::FocusGained { .. }
            | Self::RoundEnded { .. }
            | Self::BriefingSkipped { .. }
            | Self::FaultRevealed { .. }
            | Self::FaultCleared { .. }
            | Self::Disabled { .. }
            | Self::FuelChanged { .. }
            | Self::DialTurned { .. }
            | Self::RungCompleted { .. }
            | Self::TokenPlaced { .. }
            | Self::ReserveDrawn { .. }
            | Self::TimeUp
            | Self::NoPlacement
            | Self::AbilitiesDealt { .. }
            | Self::AbilityUsed { .. }
            | Self::AbilityApplied { .. }
            | Self::WindowOpened { .. }
            | Self::Left { .. }
            | Self::GameOver(_) => None,
        }
    }
}

impl fmt::Display for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BriefingStarted { round, altitude } => {
                write!(f, "Round {round} at {altitude} ft: Briefing")
            }
            Self::Ready { seat } => write!(f, "{seat} is ready"),
            Self::RetryCollected => f.write_str("A Retry token is available"),
            Self::TrafficRolled {
                roll,
                segment: Some(segment),
            } => {
                write!(
                    f,
                    "Traffic die: {roll}, traffic added at segment {}",
                    segment + 1
                )
            }
            Self::TrafficRolled {
                roll,
                segment: None,
            } => {
                write!(f, "Traffic die: {roll}, but no traffic tokens are left")
            }
            Self::SynchronisationRolled { value } => write!(f, "Synchronisation rolled {value}"),
            Self::SynchronisationDiscarded => {
                f.write_str("Synchronisation: no legal space for the Traffic die")
            }
            Self::DiceRolled { seat, dice } => write!(f, "{seat} rolled {}", faces(dice)),
            Self::RoundStarted { round, first } => {
                write!(f, "Round {round}: {first} places first")
            }
            Self::RetrySpent { seat } => write!(f, "{seat} spent a Retry token"),
            Self::Rerolled { seat, dice } => write!(f, "{seat} rerolled: {}", faces(dice)),
            Self::RerollCount { seat, count } => write!(f, "{seat} rerolled {count} dice"),
            Self::DiePlaced {
                seat,
                slot,
                value,
                focus: 0,
            } => {
                write!(f, "{seat} placed a {value} on {slot}")
            }
            Self::DiePlaced {
                seat,
                slot,
                value,
                focus,
            } => {
                write!(f, "{seat} placed a {value} on {slot} (Focus {focus:+})")
            }
            Self::TiltChanged { from, to } => write!(f, "Tilt {from} to {to}"),
            Self::SpeedResolved { speed, advance } => {
                write!(f, "Speed {speed}: advance {advance}")
            }
            Self::FinalSpeed { speed } => write!(f, "Final speed {speed}"),
            Self::Advanced { from, to } => {
                write!(f, "Flew from segment {} to {}", from + 1, to + 1)
            }
            Self::TrafficCleared { segment } => {
                write!(f, "Traffic cleared at segment {}", segment + 1)
            }
            Self::Deployed { slot } => write!(f, "{slot} deployed"),
            Self::DragChanged { low, high } => write!(f, "Drag thresholds {low}–{high}"),
            Self::BrakesChanged { rating } => write!(f, "Brake rating {rating}"),
            Self::FocusGained { total } => write!(f, "Focus tokens: {total}"),
            Self::RoundEnded { round } => write!(f, "Round {round} ended; descending"),
            Self::BriefingSkipped { round, altitude } => {
                write!(
                    f,
                    "Round {round} at {altitude} ft: radio silence, no Briefing"
                )
            }
            Self::FaultRevealed { .. }
            | Self::FaultCleared { .. }
            | Self::Disabled { .. }
            | Self::FuelChanged { .. }
            | Self::DialTurned { .. }
            | Self::RungCompleted { .. }
            | Self::TokenPlaced { .. }
            | Self::AbilitiesDealt { .. }
            | Self::AbilityUsed { .. }
            | Self::AbilityApplied { .. }
            | Self::DieTurned { .. }
            | Self::DieExchanged { .. }
            | Self::WindowOpened { .. } => self.fmt_modules_and_abilities(f),
            Self::ReserveDrawn { seat } => write!(f, "{seat} took a die from the reserve"),
            Self::TimeUp => f.write_str("Time is up: unplaced dice are ignored"),
            Self::NoPlacement => f.write_str("No more dice can be placed: the rest are ignored"),
            Self::Left { seat } => write!(f, "{seat} left the cockpit"),
            Self::GameOver(outcome) => write!(f, "{outcome}"),
        }
    }
}

impl Event {
    /// The text of module and ability events (the others are written by `Display`).
    fn fmt_modules_and_abilities(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FaultRevealed { fault } => write!(f, "Fault revealed: {fault}"),
            Self::FaultCleared { fault } => {
                write!(
                    f,
                    "Fault {} cleared: {} works again",
                    fault.name(),
                    fault.target()
                )
            }
            Self::Disabled { slot } => write!(f, "{slot} is disabled by a fault: no effect"),
            Self::FuelChanged { level } if *level < 0 => f.write_str("Fuel X"),
            Self::FuelChanged { level } => write!(f, "Fuel {level}"),
            Self::DialTurned { position, modifier } => {
                write!(f, "Wind dial at {position}: speed {modifier:+}")
            }
            Self::RungCompleted { rung } => {
                write!(f, "Icy Brake rung {} completed", rung.saturating_add(1))
            }
            Self::TokenPlaced { seat, slot, value } => {
                write!(f, "{seat} placed trainee token {value} on {slot}")
            }
            Self::AbilitiesDealt { abilities } if abilities.is_empty() => {
                f.write_str("No special abilities")
            }
            Self::AbilitiesDealt { abilities } => {
                let names: Vec<String> = abilities
                    .iter()
                    .map(|a| format!("{a} ({})", a.summary()))
                    .collect();
                write!(f, "Special abilities: {}", names.join("; "))
            }
            Self::AbilityUsed { seat, ability } => write!(f, "{seat} used {ability}"),
            Self::AbilityApplied { ability } => write!(f, "{ability} takes effect"),
            Self::DieTurned { seat, die } => {
                write!(f, "{seat} turned a die to {}", die.value)
            }
            Self::DieExchanged { seat, die } => {
                write!(f, "{seat} exchanged a die and received {}", die.value)
            }
            Self::WindowOpened { ability, seats } => {
                let seats: Vec<String> = seats.iter().map(ToString::to_string).collect();
                write!(f, "{ability}: {} may react", seats.join(" or "))
            }
            _ => Ok(()),
        }
    }
}

fn faces(dice: &[Die]) -> String {
    let faces: Vec<String> = dice.iter().map(|d| d.value.to_string()).collect();
    faces.join(", ")
}
