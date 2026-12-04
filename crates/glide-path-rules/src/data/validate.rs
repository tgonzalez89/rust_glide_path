//! Checks on definitions and scenarios.

use crate::flight::Segment;
use crate::tuning::Tuning;

use super::{Catalogue, DataError, ModuleTag, RouteDef, Scenario, ScenarioDef, SegmentDef};

impl Scenario {
    /// Whether this scenario can be played: the checks that need no catalogue, run on bundled
    /// data and on scenarios from saves and hosts alike.
    ///
    /// # Errors
    ///
    /// Returns what is wrong.
    pub fn validate(&self) -> Result<(), String> {
        self.tuning.validate()?;
        if self.route.segments.len() < 2 {
            return Err("the route needs at least two segments".to_owned());
        }
        check_segments(&self.route.segments, &self.tuning)?;
        let has = |tag| self.modules.contains(&tag);
        let late = has(ModuleTag::LateClearance);
        let steps = self.descent.steps.len();
        if steps < 2 {
            return Err("the descent profile needs at least two steps".to_owned());
        }
        if late && steps < 3 {
            return Err("Late Clearance needs at least three steps".to_owned());
        }
        if self.abilities > 2 {
            return Err("at most two special abilities".to_owned());
        }
        if self.chosen.len() > usize::from(self.abilities) {
            return Err("more abilities chosen than are in play".to_owned());
        }
        let clashes = [
            (ModuleTag::Fuel, ModuleTag::FuelLeak),
            (ModuleTag::Crosswind, ModuleTag::Headwind),
            (ModuleTag::EngineOut, ModuleTag::FuelLeak),
        ];
        if let Some((a, b)) = clashes.into_iter().find(|(a, b)| has(*a) && has(*b)) {
            return Err(format!("{a:?} and {b:?} do not go together"));
        }
        if !self.faults.is_empty() && !has(ModuleTag::SystemFaults) {
            return Err("fault tokens without System Faults".to_owned());
        }
        // Engine Out moves the plane one segment each round but the final: the runway must be
        // exactly that far away.
        let rounds = steps.saturating_sub(1 + usize::from(late));
        if has(ModuleTag::EngineOut) && self.route.segments.len() != rounds + 1 {
            return Err(
                "Engine Out needs a route as long as the rounds before the final one".to_owned(),
            );
        }
        Ok(())
    }
}

/// Heading windows within the tilt limits, and no more traffic than tokens.
pub(super) fn check_segments(segments: &[Segment], tuning: &Tuning) -> Result<(), String> {
    let max = tuning.max_tilt;
    for (index, segment) in segments.iter().enumerate() {
        if let Some(heading) = &segment.heading {
            if heading.is_empty() {
                return Err(format!("segment {index}: empty heading"));
            }
            if heading.iter().any(|tilt| tilt.abs() > max) {
                return Err(format!("segment {index}: heading beyond ±{max}"));
            }
        }
    }
    let traffic: u32 = segments.iter().map(|s| u32::from(s.traffic)).sum();
    if traffic > u32::from(tuning.traffic_tokens) {
        return Err("more traffic than tokens".to_owned());
    }
    Ok(())
}

impl Catalogue {
    pub(super) fn check(&self) -> Result<(), DataError> {
        unique("route", self.routes.iter().map(|r| r.id.as_str()))?;
        unique("profile", self.profiles.iter().map(|p| p.id.as_str()))?;
        unique("scenario", self.scenarios.iter().map(|s| s.id.as_str()))?;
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

    pub(super) fn check_route(&self, route: &RouteDef) -> Result<(), DataError> {
        if route.segments.len() < 2 {
            return Err(invalid(&route.id, "a route needs at least two segments"));
        }
        let segments: Vec<Segment> = route.segments.iter().map(SegmentDef::resolve).collect();
        check_segments(&segments, &self.tuning).map_err(|problem| invalid(&route.id, problem))
    }

    pub(super) fn check_scenario(&self, scenario: &ScenarioDef) -> Result<(), DataError> {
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
        if let Some(extra) = scenario
            .extra_traffic
            .iter()
            .find(|extra| extra.segment >= route.segments.len())
        {
            return Err(invalid(
                &scenario.id,
                format!(
                    "extra traffic on segment {}, but route {} has {} segments",
                    extra.segment,
                    route.id,
                    route.segments.len()
                ),
            ));
        }
        self.scenario(&scenario.id)?
            .validate()
            .map_err(|problem| invalid(&scenario.id, problem))
    }
}

fn unique<'a>(kind: &'static str, ids: impl Iterator<Item = &'a str>) -> Result<(), DataError> {
    let mut seen: Vec<&str> = Vec::new();
    for id in ids {
        if seen.contains(&id) {
            return Err(DataError::Duplicate {
                kind,
                id: id.to_owned(),
            });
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
