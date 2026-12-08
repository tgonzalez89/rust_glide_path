//! Balance values (rules: the values marked "tunable").

use serde::{Deserialize, Serialize};

/// Number of physical Focus tokens available.
pub const FOCUS_TOKEN_LIMIT: u8 = 3;
/// Number of physical Retry tokens available, shared by the crew, supply and altitude track.
pub const RETRY_TOKEN_LIMIT: u8 = 3;

/// Balance values of a game.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tuning {
    /// Dice each seat rolls per round.
    pub dice_per_seat: u8,
    /// The low drag threshold at the start.
    pub start_low: u8,
    /// The high drag threshold at the start.
    pub start_high: u8,
    /// The largest tilt (either way) before the plane stalls.
    pub max_tilt: i8,
    /// Traffic tokens in the supply, including those placed at setup.
    pub traffic_tokens: u8,
    /// Retry tokens in the game.
    pub retry_tokens: u8,
    /// The most Focus tokens the crew may hold.
    pub focus_capacity: u8,
    /// Fuel at the start (Fuel, Fuel Leak).
    pub fuel: i16,
    /// Fuel burnt at the end of a round with nothing on the Fuel slot.
    pub fuel_penalty: i16,
    /// The Wind ring's speed modifier at each position (reversing it negates them).
    #[serde(alias = "crosswind")]
    pub wind_values: Vec<i8>,
    /// The Icy Brake ladder's rung values, in order.
    pub icy_rungs: Vec<u8>,
    /// The brake rating once every rung is completed.
    pub icy_final: u8,
    /// Seconds of placement per round (Timer).
    pub round_seconds: u64,
    /// Dice in hand with Low Visibility (the rest are the reserve).
    pub low_visibility_hand: u8,
}

impl Tuning {
    /// Whether these values make a playable game.
    ///
    /// # Errors
    ///
    /// Returns what is wrong.
    pub fn validate(&self) -> Result<(), String> {
        let checks = [
            (
                (1..=6).contains(&self.dice_per_seat),
                "dice per seat must be 1 to 6",
            ),
            (
                (1..=self.dice_per_seat).contains(&self.low_visibility_hand),
                "the Low Visibility hand must be 1 to the dice per seat",
            ),
            (
                self.start_low <= self.start_high,
                "the low drag threshold is above the high one",
            ),
            ((0..=6).contains(&self.max_tilt), "max tilt must be 0 to 6"),
            (
                self.retry_tokens <= RETRY_TOKEN_LIMIT,
                "there can be at most 3 Retry tokens",
            ),
            (
                self.focus_capacity <= FOCUS_TOKEN_LIMIT,
                "there can be at most 3 Focus tokens",
            ),
            (self.fuel > 0, "fuel must start above 0"),
            (self.fuel_penalty >= 0, "the fuel penalty can't be negative"),
            (
                !self.wind_values.is_empty(),
                "the Wind ring needs a position",
            ),
            (
                self.wind_values.iter().all(|v| (-6..=6).contains(v)),
                "Wind values must be -6 to 6",
            ),
            (
                (1..=6).contains(&self.icy_rungs.len()),
                "the Icy ladder needs 1 to 6 rungs",
            ),
            (
                self.icy_rungs.iter().all(|v| (1..=6).contains(v)),
                "Icy rung values must be die faces",
            ),
            (
                self.icy_rungs.last().is_some_and(|last| {
                    (1..=6).contains(&self.icy_final) && self.icy_final >= *last
                }),
                "the final Icy rating must be a die face at least as high as the last rung",
            ),
            (self.round_seconds > 0, "the round timer needs time"),
        ];
        match checks.into_iter().find(|(ok, _)| !ok) {
            Some((_, problem)) => Err(problem.to_owned()),
            None => Ok(()),
        }
    }
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            dice_per_seat: 4,
            start_low: 5,
            start_high: 8,
            max_tilt: 2,
            traffic_tokens: 12,
            retry_tokens: RETRY_TOKEN_LIMIT,
            focus_capacity: FOCUS_TOKEN_LIMIT,
            fuel: 20,
            fuel_penalty: 6,
            wind_values: vec![
                3, 3, 2, 2, 1, 0, -1, -2, -2, -3, -3, -3, -2, -2, -1, 0, 1, 2, 2, 3,
            ],
            icy_rungs: vec![2, 3, 4, 5],
            icy_final: 6,
            round_seconds: 60,
            low_visibility_hand: 2,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icy_final_must_be_a_die_face_at_least_as_high_as_the_last_rung() {
        let mut tuning = Tuning {
            icy_final: 0,
            ..Tuning::default()
        };
        assert!(tuning.validate().is_err());

        tuning.icy_final = 4;
        assert!(tuning.validate().is_err());

        tuning.icy_final = 5;
        assert_eq!(tuning.validate(), Ok(()));
    }
}
