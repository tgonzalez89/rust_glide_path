//! The approach route (horizontal progress) and the descent profile (rounds).

use serde::{Deserialize, Serialize};

use crate::data::ModuleTag;
use crate::outcome::LossReason;
use crate::types::Seat;

/// Something that happens while the plane is on a segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RouteEvent {
    /// Reveal a fault at the start of the round (System Faults).
    Fault,
    /// At the end of the round: the next round has no Briefing.
    RadioSilence,
}

impl RouteEvent {
    /// The route events that need a module.
    pub const ALL: [Self; 2] = [Self::Fault, Self::RadioSilence];

    /// The module that supplies this event's rules.
    #[must_use]
    pub const fn required_module(self) -> ModuleTag {
        match self {
            Self::Fault => ModuleTag::SystemFaults,
            Self::RadioSilence => ModuleTag::RadioSilence,
        }
    }
}

/// Weather at an altitude step (rules §8.10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Weather {
    /// Each placement rerolls the pilot's other dice.
    Turbulence,
    /// Only some dice in hand; the rest come from a reserve.
    LowVisibility,
}

/// One position on the approach route.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Segment {
    /// Traffic tokens here now.
    pub traffic: u8,
    /// Traffic dice rolled at the start of a round while the plane is here.
    pub traffic_dice: u8,
    /// The tilts the plane may leave this segment with, if restricted.
    pub heading: Option<Vec<i8>>,
    /// What happens while the plane is here.
    #[serde(default)]
    pub events: Vec<RouteEvent>,
}

impl Segment {
    /// Whether this segment has `event`.
    #[must_use]
    pub fn has(&self, event: RouteEvent) -> bool {
        self.events.contains(&event)
    }
}

/// The artwork used for traffic on an approach route.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrafficMarker {
    /// The standard airplane marker.
    #[default]
    Airplane,
    /// The penguin marker used on some routes.
    Penguin,
}

/// The approach route: segments from the start to the runway (the last one).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Route {
    /// Short identifier (for example `"RVK"`).
    pub id: String,
    /// Name shown to players.
    pub name: String,
    /// The route's traffic marker artwork.
    #[serde(default)]
    pub traffic_marker: TrafficMarker,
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

    /// Whether the plane may leave segment `index` with this tilt (rules §5.2): inside its
    /// heading window, not the runway, no traffic.
    ///
    /// # Errors
    ///
    /// The loss that leaving would cause.
    pub fn check_leave(&self, index: usize, tilt: i8) -> Result<(), LossReason> {
        let leaving = self.segments.get(index).ok_or(LossReason::Overshoot)?;
        if leaving
            .heading
            .as_ref()
            .is_some_and(|heading| !heading.contains(&tilt))
        {
            return Err(LossReason::OffCourse);
        }
        if index >= self.runway() {
            return Err(LossReason::Overshoot);
        }
        if leaving.traffic > 0 {
            return Err(LossReason::Collision);
        }
        Ok(())
    }

    /// Whether the plane may fly `steps` segments from here with this tilt.
    ///
    /// # Errors
    ///
    /// The loss that the first bad step would cause.
    pub fn check_advance(&self, steps: u8, tilt: i8) -> Result<(), LossReason> {
        (0..usize::from(steps)).try_for_each(|step| self.check_leave(self.current + step, tilt))
    }
}

/// One step of the descent profile (one round).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AltitudeStep {
    /// Altitude label (feet).
    pub altitude: u16,
    /// Who places first in this round.
    pub first: Seat,
    /// A Retry token is still on this step.
    pub retry: bool,
    /// The weather during this round.
    #[serde(default)]
    pub weather: Vec<Weather>,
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
