//! Routes, descent profiles and scenarios loaded from external RON files.
//!
//! Definitions are checked when the [`Catalogue`] is built, and resolved into a playable
//! [`Scenario`] on demand.

mod defs;
mod load;
#[cfg(test)]
mod tests;
mod validate;

use serde::{Deserialize, Serialize};

use crate::abilities::AbilityId;
use crate::flight::{AltitudeStep, Descent, Route, Segment};
use crate::tuning::Tuning;

pub use defs::{
    ExtraTraffic, ModuleTag, ProfileDef, RouteDef, ScenarioDef, SegmentDef, StepDef, Tier,
};

/// A playable scenario: the game's configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    /// Short identifier.
    pub id: String,
    /// Name shown to players.
    pub name: String,
    /// Difficulty label for this scenario.
    pub tier: Tier,
    /// The route, with setup traffic placed.
    pub route: Route,
    /// The descent profile.
    pub descent: Descent,
    /// Active modules.
    #[serde(default)]
    pub modules: Vec<ModuleTag>,
    /// Turn the Wind ring over for headwind.
    #[serde(default)]
    pub wind_reverse: bool,
    /// Steps skipped by Late Clearance; defaults to one.
    #[serde(default = "defs::default_late_clearance_offset")]
    pub late_clearance_offset: usize,
    /// How many special abilities are in play.
    #[serde(default)]
    pub abilities: u8,
    /// Abilities picked for this game (the rest of `abilities` is dealt at random).
    #[serde(default)]
    pub chosen: Vec<AbilityId>,
    /// Balance values.
    pub tuning: Tuning,
}

/// A scenario as listed in a menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScenarioInfo {
    /// Short identifier.
    pub id: String,
    /// Name shown to players.
    pub name: String,
    /// Difficulty label.
    pub tier: Tier,
    /// Active modules.
    pub modules: Vec<ModuleTag>,
    /// Whether the Wind ring is reversed.
    pub wind_reverse: bool,
    /// How many special abilities are in play.
    pub abilities: u8,
    /// Why it cannot be played yet, if it cannot.
    pub unsupported: Option<String>,
}

/// Why data could not be loaded or a scenario not resolved.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DataError {
    /// A file did not parse.
    #[error("{file}: {message}")]
    Parse {
        /// The file.
        file: String,
        /// What went wrong.
        message: String,
    },
    /// A data file or directory could not be read.
    #[error("{path}: {message}")]
    Io {
        /// The file or directory.
        path: String,
        /// What went wrong.
        message: String,
    },
    /// The data format is not supported.
    #[error("{path}: data version {version} is not supported (expected {supported})")]
    Version {
        /// The metadata file.
        path: String,
        /// The version in the file.
        version: u32,
        /// The supported version.
        supported: u32,
    },
    /// Two definitions of one kind share an id.
    #[error("two {kind}s are called {id}")]
    Duplicate {
        /// What kind of definition ("route", "profile", "scenario").
        kind: &'static str,
        /// The shared id.
        id: String,
    },
    /// A definition is not valid.
    #[error("{id}: {problem}")]
    Invalid {
        /// The definition.
        id: String,
        /// What is wrong.
        problem: String,
    },
    /// A referenced definition does not exist.
    #[error("{id} refers to unknown {what} {target}")]
    Unknown {
        /// The definition that refers.
        id: String,
        /// What kind of definition.
        what: &'static str,
        /// The missing id.
        target: String,
    },
    /// The scenario needs rules not implemented yet.
    #[error("{id} needs {what}, which is not supported yet")]
    Unsupported {
        /// The scenario.
        id: String,
        /// The missing rules.
        what: String,
    },
    /// No scenario has this id.
    #[error("no scenario {0}")]
    NoSuchScenario(String),
}

/// Every route, profile and scenario, checked.
#[derive(Debug, Clone)]
pub struct Catalogue {
    routes: Vec<RouteDef>,
    profiles: Vec<ProfileDef>,
    scenarios: Vec<ScenarioDef>,
    tuning: Tuning,
    overrides: Vec<String>,
}

impl Catalogue {
    /// A catalogue of these definitions, checked against the default [`Tuning`].
    ///
    /// # Errors
    ///
    /// Returns an error if a definition is invalid or refers to a missing one.
    pub fn new(
        routes: Vec<RouteDef>,
        profiles: Vec<ProfileDef>,
        scenarios: Vec<ScenarioDef>,
    ) -> Result<Self, DataError> {
        let catalogue = Self {
            routes,
            profiles,
            scenarios,
            tuning: Tuning::default(),
            overrides: Vec::new(),
        };
        catalogue.check()?;
        Ok(catalogue)
    }

    /// Definitions replaced by the custom data layer.
    #[must_use]
    pub fn overrides(&self) -> &[String] {
        &self.overrides
    }

    /// The scenarios, in file order.
    #[must_use]
    pub fn scenarios(&self) -> Vec<ScenarioInfo> {
        self.scenarios
            .iter()
            .map(|def| ScenarioInfo {
                id: def.id.clone(),
                name: def.name.clone(),
                tier: def.tier,
                modules: def.modules.clone(),
                wind_reverse: def.wind_reverse,
                abilities: def.abilities,
                unsupported: self.scenario(&def.id).err().map(|e| e.to_string()),
            })
            .collect()
    }

    /// The playable scenario `id`.
    ///
    /// # Errors
    ///
    /// Returns an error if there is no such scenario or it needs unsupported rules.
    pub fn scenario(&self, id: &str) -> Result<Scenario, DataError> {
        let def = self
            .scenarios
            .iter()
            .find(|s| s.id == id)
            .ok_or_else(|| DataError::NoSuchScenario(id.to_owned()))?;
        let unknown = |what, target: &str| DataError::Unknown {
            id: def.id.clone(),
            what,
            target: target.to_owned(),
        };
        let route = self
            .route(&def.route)
            .ok_or_else(|| unknown("route", &def.route))?;
        let profile = self
            .profile(&def.profile)
            .ok_or_else(|| unknown("profile", &def.profile))?;
        let mut segments: Vec<Segment> = route.segments.iter().map(SegmentDef::resolve).collect();
        for extra in &def.extra_traffic {
            let segment = segments
                .get_mut(extra.segment)
                .ok_or_else(|| unknown("segment", &extra.segment.to_string()))?;
            segment.traffic = segment.traffic.saturating_add(extra.count);
        }
        Ok(Scenario {
            id: def.id.clone(),
            name: def.name.clone(),
            tier: def.tier,
            route: Route {
                id: route.id.clone(),
                name: route.name.clone(),
                traffic_marker: route.traffic_marker,
                segments,
                current: 0,
            },
            descent: Descent {
                id: profile.id.clone(),
                name: profile.name.clone(),
                steps: profile
                    .steps
                    .iter()
                    .map(|s| AltitudeStep {
                        altitude: s.altitude,
                        first: s.first,
                        retry: s.retry,
                        weather: s.weather.clone(),
                    })
                    .collect(),
                current: 0,
            },
            modules: def.modules.clone(),
            wind_reverse: def.wind_reverse,
            late_clearance_offset: def.late_clearance_offset,
            abilities: def.abilities,
            chosen: Vec::new(),
            tuning: self.tuning.clone(),
        })
    }

    fn route(&self, id: &str) -> Option<&RouteDef> {
        self.routes.iter().find(|r| r.id == id)
    }

    fn profile(&self, id: &str) -> Option<&ProfileDef> {
        self.profiles.iter().find(|p| p.id == id)
    }
}
