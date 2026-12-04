//! Basic types: seats, dice, value sets and slot identifiers.

use std::fmt;

use serde::{Deserialize, Serialize};

/// One of the two pilots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Seat {
    /// The Captain (blue dice).
    Captain,
    /// The First Officer (orange dice).
    FirstOfficer,
}

impl Seat {
    /// The seat's full name ("Captain", "First Officer"); `Display` gives the short one.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Captain => "Captain",
            Self::FirstOfficer => "First Officer",
        }
    }

    /// Both seats, Captain first.
    pub const ALL: [Self; 2] = [Self::Captain, Self::FirstOfficer];

    /// The other pilot.
    #[must_use]
    pub const fn partner(self) -> Self {
        match self {
            Self::Captain => Self::FirstOfficer,
            Self::FirstOfficer => Self::Captain,
        }
    }
}

impl fmt::Display for Seat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Captain => "CPT",
            Self::FirstOfficer => "FO",
        })
    }
}

/// One value per seat.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatMap<T> {
    /// The Captain's.
    pub captain: T,
    /// The First Officer's.
    pub first_officer: T,
}

impl<T> SeatMap<T> {
    /// The value for `seat`.
    pub const fn get(&self, seat: Seat) -> &T {
        match seat {
            Seat::Captain => &self.captain,
            Seat::FirstOfficer => &self.first_officer,
        }
    }

    /// The value for `seat`, to change.
    pub const fn get_mut(&mut self, seat: Seat) -> &mut T {
        match seat {
            Seat::Captain => &mut self.captain,
            Seat::FirstOfficer => &mut self.first_officer,
        }
    }
}

/// Identifies one of a seat's dice within a round.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct DieId(pub u8);

impl fmt::Display for DieId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{}", self.0)
    }
}

/// The lowest face of a die.
pub const MIN_FACE: u8 = 1;
/// The highest face of a die.
pub const MAX_FACE: u8 = 6;

/// A die in a seat's hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[must_use]
pub struct Die {
    /// Which die.
    pub id: DieId,
    /// The face showing (1–6).
    pub value: u8,
}

impl Die {
    /// The die turned to its opposite face (Mirror Image: `7 - value`).
    pub const fn flipped(self) -> Self {
        Self {
            id: self.id,
            value: MAX_FACE + MIN_FACE - self.value,
        }
    }
}

/// A set of die values (1–6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValueSet(u8);

impl ValueSet {
    /// Every value.
    pub const ANY: Self = Self(0b111_1110);

    /// The set of `values` (values outside 1–6 are ignored).
    #[must_use]
    pub fn of(values: &[u8]) -> Self {
        Self(
            values
                .iter()
                .filter(|v| (MIN_FACE..=MAX_FACE).contains(*v))
                .fold(0, |bits, v| bits | (1 << v)),
        )
    }

    /// Whether `value` is in the set.
    #[must_use]
    pub const fn contains(self, value: u8) -> bool {
        value >= MIN_FACE && value <= MAX_FACE && self.0 & (1 << value) != 0
    }

    /// The values in the set, lowest first.
    pub fn values(self) -> impl Iterator<Item = u8> {
        (MIN_FACE..=MAX_FACE).filter(move |v| self.contains(*v))
    }
}

impl fmt::Display for ValueSet {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if *self == Self::ANY {
            return f.write_str("any");
        }
        let values: Vec<String> = self.values().map(|v| v.to_string()).collect();
        f.write_str(&values.join("/"))
    }
}

/// Who may use a slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SeatRule {
    /// Only this seat.
    Only(Seat),
    /// Either seat.
    Either,
}

impl SeatRule {
    /// Whether `seat` may use the slot.
    #[must_use]
    pub fn allows(self, seat: Seat) -> bool {
        match self {
            Self::Only(only) => only == seat,
            Self::Either => true,
        }
    }
}

/// A group of related slots with a shared effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum StationKind {
    /// Changes the tilt once both dice are placed (mandatory).
    Attitude,
    /// Sets the speed once both dice are placed (mandatory).
    Thrust,
    /// Clears traffic ahead.
    Comms,
    /// Deploys a gear leg (raises the low drag threshold).
    Gear,
    /// Deploys a flap stage, in order (raises the high drag threshold).
    Flaps,
    /// Deploys a brake, in order (sets the brake rating).
    Brakes,
    /// Gains a Focus token.
    Focus,
    /// Burns fuel (Fuel module).
    Fuel,
    /// Takes a trainee token (Trainee module).
    Training,
    /// The Icy Brake ladder, two slots per rung (Icy Runway module).
    IcyRung,
    /// A revealed fault token, cleared by a matching die (System Faults module).
    Fault,
}

impl fmt::Display for StationKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Attitude => "Attitude",
            Self::Thrust => "Thrust",
            Self::Comms => "Comms",
            Self::Gear => "Gear",
            Self::Flaps => "Flaps",
            Self::Brakes => "Brakes",
            Self::Focus => "Focus",
            Self::Fuel => "Fuel",
            Self::Training => "Training",
            Self::IcyRung => "Icy Brakes",
            Self::Fault => "Fault",
        })
    }
}

/// Identifies a slot: its station and its position there (from 0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SlotId {
    /// The station.
    pub station: StationKind,
    /// Position within the station.
    pub index: u8,
}

impl SlotId {
    /// Slot `index` of `station`.
    #[must_use]
    pub const fn new(station: StationKind, index: u8) -> Self {
        Self { station, index }
    }

    /// The other slot of this slot's Icy rung (rung `n` is slots `2n` and `2n + 1`).
    #[must_use]
    pub const fn rung_partner(self) -> Self {
        Self::new(StationKind::IcyRung, self.index ^ 1)
    }

    /// The Icy rung this slot belongs to.
    #[must_use]
    pub const fn rung(self) -> usize {
        self.index as usize / 2
    }
}

impl fmt::Display for SlotId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.station, u16::from(self.index) + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_sets() {
        let set = ValueSet::of(&[2, 3, 9]);
        assert!(set.contains(2) && set.contains(3));
        assert!(!set.contains(1) && !set.contains(9) && !set.contains(0));
        assert_eq!(set.values().collect::<Vec<_>>(), vec![2, 3]);
        assert_eq!(set.to_string(), "2/3");
        assert_eq!(ValueSet::ANY.to_string(), "any");
        assert!(ValueSet::ANY.values().eq(1..=6));
    }

    #[test]
    fn seats() {
        assert_eq!(Seat::Captain.partner(), Seat::FirstOfficer);
        assert_eq!(Seat::FirstOfficer.to_string(), "FO");
        assert!(SeatRule::Either.allows(Seat::Captain));
        assert!(!SeatRule::Only(Seat::Captain).allows(Seat::FirstOfficer));
        assert_eq!(SlotId::new(StationKind::Gear, 1).to_string(), "Gear 2");
    }
}
