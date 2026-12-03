//! Routes, descent profiles and scenarios as data (RON files embedded in the crate).
//!
//! Definitions are checked when the [`Catalogue`] is built, and resolved into a playable
//! [`Scenario`] on demand. A scenario that needs rules not implemented yet fails to resolve
//! with [`DataError::Unsupported`].

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::flight::{AltitudeStep, Descent, Route, Segment};
use crate::tuning::Tuning;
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

/// Something that happens while the plane is on a segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RouteEvent {
    /// Reveal a fault (System Faults).
    Fault,
    /// The next round has no Briefing.
    RadioSilence,
}

/// A segment as written in a route file.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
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

/// A route file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteDef {
    /// Short identifier.
    pub id: String,
    /// Name shown to players.
    pub name: String,
    /// Difficulty label.
    pub tier: Tier,
    /// Segments from the start; the last is the runway.
    pub segments: Vec<SegmentDef>,
}

/// Weather at an altitude step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Weather {
    /// Dice are rerolled after each placement.
    Turbulence,
    /// Fewer dice in hand.
    LowVisibility,
}

/// A descent step as written in a profile file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    /// Fuel lost with uneven thrust.
    FuelLeak,
    /// Trainee board and tokens.
    Trainee,
    /// Crosswind dial.
    Crosswind,
    /// Crosswind with negated values.
    Headwind,
    /// Icy Brake ladder.
    IcyRunway,
    /// Fault tokens.
    SystemFaults,
    /// Round timer.
    Timer,
    /// Gear blocked.
    StuckGear,
    /// Thrust blocked, automatic advance.
    EngineOut,
    /// Start one step lower.
    LateClearance,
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
pub struct ScenarioDef {
    /// Short identifier (for example `"S01"`).
    pub id: String,
    /// Name shown to players.
    pub name: String,
    /// The route's id.
    pub route: String,
    /// The descent profile's id.
    pub profile: String,
    /// Active modules.
    #[serde(default)]
    pub modules: Vec<ModuleTag>,
    /// Special abilities in play.
    #[serde(default)]
    pub abilities: u8,
    /// Extra traffic at setup.
    #[serde(default)]
    pub extra_traffic: Vec<ExtraTraffic>,
}

/// A playable scenario: the game's configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scenario {
    /// Short identifier.
    pub id: String,
    /// Name shown to players.
    pub name: String,
    /// Difficulty label (the route's).
    pub tier: Tier,
    /// The route, with setup traffic placed.
    pub route: Route,
    /// The descent profile.
    pub descent: Descent,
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
    #[error("duplicate id {0}")]
    Duplicate(String),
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
    ("routes/rvk.ron", include_str!("../data/routes/rvk.ron")),
    ("routes/mrb.ron", include_str!("../data/routes/mrb.ron")),
];
const PROFILES: &[(&str, &str)] = &[
    (
        "profiles/calm.ron",
        include_str!("../data/profiles/calm.ron"),
    ),
    (
        "profiles/brisk.ron",
        include_str!("../data/profiles/brisk.ron"),
    ),
];
const SCENARIOS: &[(&str, &str)] = &[
    (
        "scenarios/s01.ron",
        include_str!("../data/scenarios/s01.ron"),
    ),
    (
        "scenarios/s02.ron",
        include_str!("../data/scenarios/s02.ron"),
    ),
];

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
        Self::new(parse(ROUTES)?, parse(PROFILES)?, parse(SCENARIOS)?)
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
                tier: self.route(&def.route).map_or(Tier::Routine, |r| r.tier),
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
        let unsupported = |what: String| DataError::Unsupported {
            id: def.id.clone(),
            what,
        };
        if let Some(module) = def.modules.first() {
            return Err(unsupported(format!("the {module:?} module")));
        }
        if def.abilities > 0 {
            return Err(unsupported("special abilities".to_owned()));
        }
        if let Some(event) = route.segments.iter().flat_map(|s| &s.events).next() {
            return Err(unsupported(format!("the {event:?} route event")));
        }
        if let Some(weather) = profile.steps.iter().flat_map(|s| &s.weather).next() {
            return Err(unsupported(format!("{weather:?} weather")));
        }
        let mut segments: Vec<Segment> = route
            .segments
            .iter()
            .map(|s| Segment {
                traffic: s.traffic,
                traffic_dice: s.traffic_dice,
                heading: s.heading.clone(),
            })
            .collect();
        for extra in &def.extra_traffic {
            let segment = segments
                .get_mut(extra.segment)
                .ok_or_else(|| unknown("segment", &extra.segment.to_string()))?;
            segment.traffic = segment.traffic.saturating_add(extra.count);
        }
        Ok(Scenario {
            id: def.id.clone(),
            name: def.name.clone(),
            tier: route.tier,
            route: Route {
                id: route.id.clone(),
                name: route.name.clone(),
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
                    })
                    .collect(),
                current: 0,
            },
            tuning: self.tuning.clone(),
        })
    }

    fn route(&self, id: &str) -> Option<&RouteDef> {
        self.routes.iter().find(|r| r.id == id)
    }

    fn profile(&self, id: &str) -> Option<&ProfileDef> {
        self.profiles.iter().find(|p| p.id == id)
    }

    fn check(&self) -> Result<(), DataError> {
        unique(self.routes.iter().map(|r| r.id.as_str()))?;
        unique(self.profiles.iter().map(|p| p.id.as_str()))?;
        unique(self.scenarios.iter().map(|s| s.id.as_str()))?;
        for route in &self.routes {
            self.check_route(route)?;
        }
        for profile in &self.profiles {
            if profile.steps.len() < 2 {
                return Err(invalid(&profile.id, "a profile needs at least two steps"));
            }
        }
        for scenario in &self.scenarios {
            self.check_scenario(scenario)?;
        }
        Ok(())
    }

    fn check_route(&self, route: &RouteDef) -> Result<(), DataError> {
        if route.segments.len() < 2 {
            return Err(invalid(&route.id, "a route needs at least two segments"));
        }
        let max = self.tuning.max_tilt;
        for (index, segment) in route.segments.iter().enumerate() {
            if let Some(heading) = &segment.heading {
                if heading.is_empty() {
                    return Err(invalid(
                        &route.id,
                        format!("segment {index}: empty heading"),
                    ));
                }
                if heading.iter().any(|tilt| tilt.abs() > max) {
                    return Err(invalid(
                        &route.id,
                        format!("segment {index}: heading beyond ±{max}"),
                    ));
                }
            }
        }
        let traffic: u32 = route.segments.iter().map(|s| u32::from(s.traffic)).sum();
        if traffic > u32::from(self.tuning.traffic_tokens) {
            return Err(invalid(&route.id, "more traffic than tokens"));
        }
        Ok(())
    }

    fn check_scenario(&self, scenario: &ScenarioDef) -> Result<(), DataError> {
        let unknown = |what, target: &str| DataError::Unknown {
            id: scenario.id.clone(),
            what,
            target: target.to_owned(),
        };
        let route = self
            .route(&scenario.route)
            .ok_or_else(|| unknown("route", &scenario.route))?;
        self.profile(&scenario.profile)
            .ok_or_else(|| unknown("profile", &scenario.profile))?;
        let mut traffic: u32 = route.segments.iter().map(|s| u32::from(s.traffic)).sum();
        for extra in &scenario.extra_traffic {
            if extra.segment >= route.segments.len() {
                return Err(unknown("segment", &extra.segment.to_string()));
            }
            traffic += u32::from(extra.count);
        }
        if traffic > u32::from(self.tuning.traffic_tokens) {
            return Err(invalid(&scenario.id, "more traffic than tokens"));
        }
        if scenario.abilities > 2 {
            return Err(invalid(&scenario.id, "at most two special abilities"));
        }
        Ok(())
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

fn unique<'a>(ids: impl Iterator<Item = &'a str>) -> Result<(), DataError> {
    let mut seen: Vec<&str> = Vec::new();
    for id in ids {
        if seen.contains(&id) {
            return Err(DataError::Duplicate(id.to_owned()));
        }
        seen.push(id);
    }
    Ok(())
}

fn invalid(id: &str, problem: impl Into<String>) -> DataError {
    DataError::Invalid {
        id: id.to_owned(),
        problem: problem.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route(id: &str, segments: Vec<SegmentDef>) -> RouteDef {
        RouteDef {
            id: id.to_owned(),
            name: id.to_owned(),
            tier: Tier::Routine,
            segments,
        }
    }

    fn profile(id: &str, steps: usize) -> ProfileDef {
        ProfileDef {
            id: id.to_owned(),
            name: id.to_owned(),
            steps: (0..steps)
                .map(|_| StepDef {
                    altitude: 0,
                    first: Seat::Captain,
                    retry: false,
                    weather: Vec::new(),
                })
                .collect(),
        }
    }

    fn scenario(id: &str, route: &str, profile: &str) -> ScenarioDef {
        ScenarioDef {
            id: id.to_owned(),
            name: id.to_owned(),
            route: route.to_owned(),
            profile: profile.to_owned(),
            modules: Vec::new(),
            abilities: 0,
            extra_traffic: Vec::new(),
        }
    }

    fn plain() -> Vec<SegmentDef> {
        vec![SegmentDef::default(), SegmentDef::default()]
    }

    #[test]
    fn bundled_data_loads_and_every_scenario_resolves() -> Result<(), DataError> {
        let catalogue = Catalogue::bundled()?;
        let scenarios = catalogue.scenarios();
        assert_ne!(scenarios.len(), 0);
        for info in scenarios {
            assert_eq!(info.unsupported, None, "{}", info.id);
            let scenario = catalogue.scenario(&info.id)?;
            assert!(scenario.route.segments.len() >= 2);
        }
        Ok(())
    }

    #[test]
    fn broken_definitions_are_rejected() {
        let short = Catalogue::new(
            vec![route("R", vec![SegmentDef::default()])],
            vec![],
            vec![],
        );
        assert!(matches!(short, Err(DataError::Invalid { .. })));

        let wide = SegmentDef {
            heading: Some(vec![3]),
            ..SegmentDef::default()
        };
        let heading = Catalogue::new(
            vec![route("R", vec![wide, SegmentDef::default()])],
            vec![],
            vec![],
        );
        assert!(matches!(heading, Err(DataError::Invalid { .. })));

        let busy = SegmentDef {
            traffic: 13,
            ..SegmentDef::default()
        };
        let traffic = Catalogue::new(
            vec![route("R", vec![busy, SegmentDef::default()])],
            vec![],
            vec![],
        );
        assert!(matches!(traffic, Err(DataError::Invalid { .. })));

        let twice = Catalogue::new(
            vec![route("R", plain()), route("R", plain())],
            vec![],
            vec![],
        );
        assert_eq!(twice.err(), Some(DataError::Duplicate("R".to_owned())));

        let missing = Catalogue::new(
            vec![route("R", plain())],
            vec![profile("P", 2)],
            vec![scenario("S", "R", "Nope")],
        );
        assert!(matches!(
            missing,
            Err(DataError::Unknown {
                what: "profile",
                ..
            })
        ));

        let flat = Catalogue::new(vec![], vec![profile("P", 1)], vec![]);
        assert!(matches!(flat, Err(DataError::Invalid { .. })));
    }

    #[test]
    fn unsupported_rules_are_reported() -> Result<(), DataError> {
        let mut fuel = scenario("S", "R", "P");
        fuel.modules.push(ModuleTag::Fuel);
        let catalogue =
            Catalogue::new(vec![route("R", plain())], vec![profile("P", 2)], vec![fuel])?;
        assert!(matches!(
            catalogue.scenario("S"),
            Err(DataError::Unsupported { .. })
        ));
        let infos = catalogue.scenarios();
        assert!(infos.first().is_some_and(|info| info.unsupported.is_some()));
        assert!(matches!(
            catalogue.scenario("X"),
            Err(DataError::NoSuchScenario(_))
        ));
        Ok(())
    }

    #[test]
    fn extra_traffic_is_placed() -> Result<(), DataError> {
        let mut busy = scenario("S", "R", "P");
        busy.extra_traffic.push(ExtraTraffic {
            segment: 1,
            count: 2,
        });
        let catalogue =
            Catalogue::new(vec![route("R", plain())], vec![profile("P", 2)], vec![busy])?;
        let scenario = catalogue.scenario("S")?;
        assert_eq!(scenario.route.traffic(), 2);
        Ok(())
    }
}
