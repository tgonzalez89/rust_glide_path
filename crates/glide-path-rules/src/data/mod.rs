//! Routes, descent profiles and scenarios as data (RON files embedded in the crate).
//!
//! Definitions are checked when the [`Catalogue`] is built, and resolved into a playable
//! [`Scenario`] on demand.

mod defs;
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
        file: &'static str,
        /// What went wrong.
        message: String,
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

/// The bundled data files, by kind.
const ROUTES: &[(&str, &str)] = &[
    ("routes/rvk.ron", include_str!("../../data/routes/rvk.ron")),
    ("routes/mrb.ron", include_str!("../../data/routes/mrb.ron")),
    ("routes/hlv.ron", include_str!("../../data/routes/hlv.ron")),
    ("routes/pnt.ron", include_str!("../../data/routes/pnt.ron")),
    ("routes/krs.ron", include_str!("../../data/routes/krs.ron")),
    ("routes/odn.ron", include_str!("../../data/routes/odn.ron")),
    ("routes/slt.ron", include_str!("../../data/routes/slt.ron")),
    ("routes/glc.ron", include_str!("../../data/routes/glc.ron")),
    ("routes/tvl.ron", include_str!("../../data/routes/tvl.ron")),
    ("routes/yul.ron", include_str!("../../data/routes/yul.ron")),
];
const PROFILES: &[(&str, &str)] = &[
    (
        "profiles/calm.ron",
        include_str!("../../data/profiles/calm.ron"),
    ),
    (
        "profiles/brisk.ron",
        include_str!("../../data/profiles/brisk.ron"),
    ),
    (
        "profiles/squall.ron",
        include_str!("../../data/profiles/squall.ron"),
    ),
    (
        "profiles/fogbank.ron",
        include_str!("../../data/profiles/fogbank.ron"),
    ),
    (
        "profiles/tempest.ron",
        include_str!("../../data/profiles/tempest.ron"),
    ),
    (
        "profiles/turbulent.ron",
        include_str!("../../data/profiles/turbulent.ron"),
    ),
];
const SCENARIOS: &[(&str, &str)] = &[
    (
        "scenarios/s00.ron",
        include_str!("../../data/scenarios/s00.ron"),
    ),
    (
        "scenarios/s01.ron",
        include_str!("../../data/scenarios/s01.ron"),
    ),
    (
        "scenarios/s02.ron",
        include_str!("../../data/scenarios/s02.ron"),
    ),
    (
        "scenarios/s03.ron",
        include_str!("../../data/scenarios/s03.ron"),
    ),
    (
        "scenarios/s04.ron",
        include_str!("../../data/scenarios/s04.ron"),
    ),
    (
        "scenarios/s05.ron",
        include_str!("../../data/scenarios/s05.ron"),
    ),
    (
        "scenarios/s06.ron",
        include_str!("../../data/scenarios/s06.ron"),
    ),
    (
        "scenarios/s07.ron",
        include_str!("../../data/scenarios/s07.ron"),
    ),
    (
        "scenarios/s08.ron",
        include_str!("../../data/scenarios/s08.ron"),
    ),
    (
        "scenarios/s09.ron",
        include_str!("../../data/scenarios/s09.ron"),
    ),
    (
        "scenarios/s10.ron",
        include_str!("../../data/scenarios/s10.ron"),
    ),
    (
        "scenarios/s11.ron",
        include_str!("../../data/scenarios/s11.ron"),
    ),
    (
        "scenarios/s12.ron",
        include_str!("../../data/scenarios/s12.ron"),
    ),
    (
        "scenarios/s13.ron",
        include_str!("../../data/scenarios/s13.ron"),
    ),
    (
        "scenarios/s14.ron",
        include_str!("../../data/scenarios/s14.ron"),
    ),
];

// Each artwork has one route and one scenario with the same source-sheet identifier.
macro_rules! artwork_catalogue {
    ($($id:literal),+ $(,)?) => {
        const ART_ROUTES: &[(&str, &str)] = &[
            $((concat!("routes/art_", $id, ".ron"),
               include_str!(concat!("../../data/routes/art_", $id, ".ron")))),+
        ];
        const ART_SCENARIOS: &[(&str, &str)] = &[
            $((concat!("scenarios/art_", $id, ".ron"),
               include_str!(concat!("../../data/scenarios/art_", $id, ".ron")))),+
        ];
    };
}

artwork_catalogue!(
    "1_01", "1_02", "1_03", "1_04", "1_05", "1_06", "1_07", "1_08", "1_09", "1_10", "1_11", "1_12",
    "1_13", "1_14", "1_15", "1_16", "1_17", "1_18", "1_19", "1_20", "1_21", "2_01", "2_02", "2_03",
    "2_04", "2_05", "2_06", "2_07", "2_08", "2_09", "2_10", "2_11", "2_12", "2_13", "2_14", "2_15",
    "2_16", "2_17", "2_18", "2_19", "2_20", "3_01", "3_02", "3_03", "3_04", "3_05", "3_06", "3_07",
    "3_08", "3_09", "3_10", "3_11", "3_12", "3_13", "3_14",
);

/// Every route, profile and scenario, checked.
#[derive(Debug, Clone)]
pub struct Catalogue {
    routes: Vec<RouteDef>,
    profiles: Vec<ProfileDef>,
    scenarios: Vec<ScenarioDef>,
    tuning: Tuning,
}

impl Catalogue {
    /// The data bundled with the game.
    ///
    /// # Errors
    ///
    /// Returns an error if a file does not parse or a definition is invalid.
    pub fn bundled() -> Result<Self, DataError> {
        let mut routes = parse(ROUTES)?;
        routes.extend(parse(ART_ROUTES)?);
        let mut scenarios = parse(SCENARIOS)?;
        scenarios.extend(parse(ART_SCENARIOS)?);
        Self::new(routes, parse(PROFILES)?, scenarios)
    }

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
        };
        catalogue.check()?;
        Ok(catalogue)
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

fn parse<T: for<'de> Deserialize<'de>>(
    files: &[(&'static str, &str)],
) -> Result<Vec<T>, DataError> {
    files
        .iter()
        .map(|(file, text)| {
            ron::from_str(text).map_err(|e| DataError::Parse {
                file,
                message: e.to_string(),
            })
        })
        .collect()
}
