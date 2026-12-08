//! The definitions in the RON data files.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::flight::{RouteEvent, Segment, TrafficMarker, Weather};
use crate::types::Seat;

/// A difficulty label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Tier {
    /// For learning.
    Routine,
    /// A step up.
    Challenging,
    /// Hard.
    Expert,
    /// The hardest.
    Legendary,
}

impl fmt::Display for Tier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

/// A segment as written in a route file.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SegmentDef {
    /// Traffic tokens placed at setup.
    pub traffic: u8,
    /// Traffic dice rolled at round start while the plane is here.
    pub traffic_dice: u8,
    /// The tilts the plane may leave with, if restricted.
    pub heading: Option<Vec<i8>>,
    /// Route events.
    pub events: Vec<RouteEvent>,
}

impl SegmentDef {
    /// The segment in play.
    pub(super) fn resolve(&self) -> Segment {
        Segment {
            traffic: self.traffic,
            traffic_dice: self.traffic_dice,
            heading: self.heading.clone(),
            events: self.events.clone(),
        }
    }
}

/// A route file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RouteDef {
    /// Short identifier.
    pub id: String,
    /// Name shown to players.
    pub name: String,
    /// The artwork used for traffic on this route.
    #[serde(default)]
    pub traffic_marker: TrafficMarker,
    /// Segments from the start; the last is the runway.
    pub segments: Vec<SegmentDef>,
}

/// A descent step as written in a profile file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StepDef {
    /// Altitude label.
    pub altitude: u16,
    /// Who places first.
    pub first: Seat,
    /// A Retry token becomes available.
    #[serde(default)]
    pub retry: bool,
    /// Weather effects.
    #[serde(default)]
    pub weather: Vec<Weather>,
}

/// A descent profile file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileDef {
    /// Short identifier.
    pub id: String,
    /// Name shown to players.
    pub name: String,
    /// Steps from the top; the last is the ground.
    pub steps: Vec<StepDef>,
}

/// An optional rule package.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModuleTag {
    /// Fuel gauge and Fuel slot.
    Fuel,
    /// Fuel Leak: fuel burns by the Thrust dice difference plus one.
    FuelLeak,
    /// Trainee board and tokens.
    Trainee,
    /// Wind ring.
    Wind,
    /// Icy Brake ladder.
    IcyRunway,
    /// Fault tokens.
    SystemFaults,
    /// Skip the next briefing on a Radio Silence space.
    RadioSilence,
    /// Round timer.
    Timer,
    /// Gear blocked.
    StuckGear,
    /// Thrust blocked, automatic advance.
    EngineOut,
    /// Start below the first altitude step.
    LateClearance,
}

pub(super) const fn default_late_clearance_offset() -> usize {
    1
}

/// Extra traffic placed at setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtraTraffic {
    /// Segment index.
    pub segment: usize,
    /// Tokens to add.
    pub count: u8,
}

/// A scenario file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScenarioDef {
    /// Short identifier (for example `"S01"`).
    pub id: String,
    /// Name shown to players.
    pub name: String,
    /// Difficulty label for this scenario.
    pub tier: Tier,
    /// The route's id.
    pub route: String,
    /// The descent profile's id.
    pub profile: String,
    /// Active modules.
    #[serde(default)]
    pub modules: Vec<ModuleTag>,
    /// Turn the Wind ring over for headwind.
    #[serde(default)]
    pub wind_reverse: bool,
    /// Steps skipped by Late Clearance; defaults to one.
    #[serde(default = "default_late_clearance_offset")]
    pub late_clearance_offset: usize,
    /// Special abilities in play.
    #[serde(default)]
    pub abilities: u8,
    /// Extra traffic at setup.
    #[serde(default)]
    pub extra_traffic: Vec<ExtraTraffic>,
}
