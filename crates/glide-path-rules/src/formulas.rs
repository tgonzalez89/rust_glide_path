//! The rules' arithmetic, as pure functions: the engine resolves with them, and computer pilots
//! and front ends use them to predict what a placement would do.

use crate::abilities::{Abilities, AbilityId};
use crate::tuning::Tuning;

/// How much an Attitude pair changes the tilt (rules §3.2): toward the seat that played the
/// higher die (Captain negative, First Officer positive). Steady Hands takes 1 off the change.
#[must_use]
pub fn tilt_change(cpt: u8, fo: u8, steady: bool) -> i16 {
    let raw = i16::from(fo) - i16::from(cpt);
    raw.signum() * (raw.abs() - i16::from(steady)).max(0)
}

/// The speed of a Thrust pair with the wind's modifier (rules §3.2, §8.4); never below 0.
#[must_use]
pub fn thrust_speed(cpt: u8, fo: u8, wind: i8) -> u8 {
    u8::try_from((i16::from(cpt) + i16::from(fo) + i16::from(wind)).max(0)).unwrap_or(u8::MAX)
}

/// Segments a speed advances the plane, given the drag thresholds (rules §3.2).
#[must_use]
pub const fn speed_to_advance(speed: u8, low: u8, high: u8) -> u8 {
    if speed < low {
        0
    } else if speed <= high {
        1
    } else {
        2
    }
}

/// Whether Feathered Throttle takes a segment off this advance: the Thrust dice differ by
/// exactly 1 and the plane moves at all (rules §7, A6).
#[must_use]
pub const fn feathers(cpt: u8, fo: u8, advance: u8) -> bool {
    cpt.abs_diff(fo) == 1 && advance > 0
}

/// How far a Comms die reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// `value - 1` segments ahead.
    Near,
    /// `value` segments ahead (Tower Liaison).
    Far,
}

/// How many segments ahead a Comms die clears traffic (rules §3.2, §7 A4).
#[must_use]
pub const fn comms_reach(value: u8, reach: Reach) -> u8 {
    match reach {
        Reach::Near => value.saturating_sub(1),
        Reach::Far => value,
    }
}

/// Fuel a leaking tank loses when Thrust resolves (rules §8.2).
#[must_use]
pub fn leak_burn(cpt: u8, fo: u8) -> i16 {
    i16::from(cpt.abs_diff(fo)) + 1
}

/// The most Focus tokens the crew may hold (Spare Thermos adds one).
#[must_use]
pub fn focus_capacity(tuning: &Tuning, abilities: &Abilities) -> u8 {
    let thermos = u8::from(abilities.has(AbilityId::SpareThermos));
    tuning.focus_capacity.saturating_add(thermos)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arithmetic_matches_the_rules() {
        assert_eq!(tilt_change(2, 5, false), 3);
        assert_eq!(tilt_change(5, 2, true), -2);
        assert_eq!(tilt_change(3, 4, true), 0);
        assert_eq!(tilt_change(4, 4, false), 0);
        assert_eq!(thrust_speed(3, 4, -2), 5);
        assert_eq!(thrust_speed(1, 1, -6), 0);
        assert_eq!(
            [4, 5, 8, 9].map(|speed| speed_to_advance(speed, 5, 8)),
            [0, 1, 1, 2]
        );
        assert!(feathers(4, 5, 1));
        assert!(!feathers(4, 5, 0));
        assert!(!feathers(4, 6, 2));
        assert_eq!(
            (comms_reach(3, Reach::Near), comms_reach(3, Reach::Far)),
            (2, 3)
        );
        assert_eq!(comms_reach(0, Reach::Near), 0);
        assert_eq!(leak_burn(2, 5), 4);
    }
}
