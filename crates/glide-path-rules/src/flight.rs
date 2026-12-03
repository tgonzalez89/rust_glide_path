//! The approach route (horizontal progress) and the descent profile (rounds).

use serde::{Deserialize, Serialize};

use crate::types::Seat;

/// One position on the approach route.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Segment {
    /// Traffic tokens here now.
    pub traffic: u8,
    /// Traffic dice rolled at the start of a round while the plane is here.
    pub traffic_dice: u8,
    /// The tilts the plane may leave this segment with, if restricted.
    pub heading: Option<Vec<i8>>,
}

/// The approach route: segments from the start to the runway (the last one).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Route {
    /// Short identifier (for example `"RVK"`).
    pub id: String,
    /// Name shown to players.
    pub name: String,
    /// The segments, start first, runway last.
    pub segments: Vec<Segment>,
    /// Where the plane is.
    pub current: usize,
}

impl Route {
    /// The runway's index.
    #[must_use]
    pub const fn runway(&self) -> usize {
        self.segments.len().saturating_sub(1)
    }

    /// Whether the plane is on the runway segment.
    #[must_use]
    pub const fn at_runway(&self) -> bool {
        self.current >= self.runway()
    }

    /// The segment the plane is on.
    #[must_use]
    pub fn here(&self) -> Option<&Segment> {
        self.segments.get(self.current)
    }

    /// Traffic tokens left on the whole route.
    #[must_use]
    pub fn traffic(&self) -> u32 {
        self.segments.iter().map(|s| u32::from(s.traffic)).sum()
    }
}

/// One step of the descent profile (one round).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AltitudeStep {
    /// Altitude label (feet).
    pub altitude: u16,
    /// Who places first in this round.
    pub first: Seat,
    /// A Retry token becomes available when this step is reached.
    pub retry: bool,
}

/// The descent profile: one step per round, the ground last.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Descent {
    /// Short identifier (for example `"Calm"`).
    pub id: String,
    /// Name shown to players.
    pub name: String,
    /// The steps, highest first, the ground last.
    pub steps: Vec<AltitudeStep>,
    /// The current step.
    pub current: usize,
}

impl Descent {
    /// The ground step's index.
    #[must_use]
    pub const fn ground(&self) -> usize {
        self.steps.len().saturating_sub(1)
    }

    /// Whether this is the final round (the ground step).
    #[must_use]
    pub const fn is_final(&self) -> bool {
        self.current >= self.ground()
    }

    /// The current step.
    #[must_use]
    pub fn step(&self) -> Option<&AltitudeStep> {
        self.steps.get(self.current)
    }
}
