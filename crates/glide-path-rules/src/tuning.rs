//! Balance values (rules: the values marked "tunable").

use serde::{Deserialize, Serialize};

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
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            dice_per_seat: 4,
            start_low: 5,
            start_high: 8,
            max_tilt: 2,
            traffic_tokens: 12,
            retry_tokens: 2,
            focus_capacity: 3,
        }
    }
}
