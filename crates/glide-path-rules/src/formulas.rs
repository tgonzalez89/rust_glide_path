//! The rules' arithmetic, as pure functions: the engine resolves with them, and computer pilots
//! and front ends use them to predict what a placement would do.

/// How much an Attitude pair changes the tilt (rules §3.2): toward the seat that played the
/// higher die (Captain negative, First Officer positive).
#[must_use]
pub fn tilt_change(cpt: u8, fo: u8) -> i16 {
    i16::from(fo) - i16::from(cpt)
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

/// How many segments ahead a Comms die clears traffic (rules §3.2).
#[must_use]
pub const fn comms_reach(value: u8) -> u8 {
    value.saturating_sub(1)
}

/// Fuel a leaking tank loses when Thrust resolves (rules §8.2).
#[must_use]
pub fn leak_burn(cpt: u8, fo: u8) -> i16 {
    i16::from(cpt.abs_diff(fo)) + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arithmetic_matches_the_rules() {
        assert_eq!(tilt_change(2, 5), 3);
        assert_eq!(tilt_change(5, 2), -3);
        assert_eq!(tilt_change(3, 4), 1);
        assert_eq!(tilt_change(4, 4), 0);
        assert_eq!(thrust_speed(3, 4, -2), 5);
        assert_eq!(thrust_speed(1, 1, -6), 0);
        assert_eq!(
            [4, 5, 8, 9].map(|speed| speed_to_advance(speed, 5, 8)),
            [0, 1, 1, 2]
        );
        assert_eq!(comms_reach(3), 2);
        assert_eq!(comms_reach(0), 0);
        assert_eq!(leak_burn(2, 5), 4);
    }
}
