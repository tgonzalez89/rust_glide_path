//! Checks on definitions and scenarios.

use crate::flight::{RouteEvent, Segment};
use crate::modules::{Modules, Trainee};
use crate::panel::Panel;
use crate::tuning::{RETRY_TOKEN_LIMIT, Tuning};
use crate::types::{Seat, SeatRule, StationKind};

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
        if self.wind_reverse && !has(ModuleTag::Wind) {
            return Err("reversed Wind requires the Wind module".to_owned());
        }
        for event in RouteEvent::ALL {
            let module = event.required_module();
            let on_route = self.route.segments.iter().any(|segment| segment.has(event));
            match (on_route, has(module)) {
                (true, false) => return Err(format!("{event:?} route event requires {module:?}")),
                (false, true) => {
                    return Err(format!("{module:?} requires a {event:?} route event"));
                }
                _ => {}
            }
        }
        let late = has(ModuleTag::LateClearance);
        let steps = self.descent.steps.len();
        if steps < 2 {
            return Err("the descent profile needs at least two steps".to_owned());
        }
        let start = if late {
            let offset = self.late_clearance_offset;
            if offset == 0 {
                return Err("Late Clearance offset must be at least one step".to_owned());
            }
            if offset > steps - 2 {
                return Err("Late Clearance must leave at least two altitude steps".to_owned());
            }
            if offset >= usize::from(u16::MAX) {
                return Err("Late Clearance offset exceeds the round counter".to_owned());
            }
            offset
        } else {
            if self.late_clearance_offset != 1 {
                return Err("Late Clearance offset requires the Late Clearance module".to_owned());
            }
            0
        };
        let all_track_tokens = self.descent.steps.iter().filter(|step| step.retry).count();
        let track_tokens = self
            .descent
            .steps
            .iter()
            .skip(start)
            .filter(|step| step.retry)
            .count();
        if all_track_tokens > usize::from(RETRY_TOKEN_LIMIT)
            || track_tokens > usize::from(self.tuning.retry_tokens)
        {
            return Err(
                "the altitude track has more Retry tokens than available (maximum 3)".to_owned(),
            );
        }
        if self.abilities > 2 {
            return Err("at most two special abilities".to_owned());
        }
        if self.chosen.len() > usize::from(self.abilities) {
            return Err("more abilities chosen than are in play".to_owned());
        }
        let clashes = [
            (ModuleTag::Fuel, ModuleTag::FuelLeak),
            (ModuleTag::EngineOut, ModuleTag::Fuel),
            (ModuleTag::EngineOut, ModuleTag::FuelLeak),
            (ModuleTag::EngineOut, ModuleTag::Wind),
        ];
        if let Some((a, b)) = clashes.into_iter().find(|(a, b)| has(*a) && has(*b)) {
            return Err(format!("{a:?} and {b:?} do not go together"));
        }
        if has(ModuleTag::EngineOut) && self.tuning.dice_per_seat < 2 {
            return Err("Engine Out needs at least two dice per seat".to_owned());
        }
        let remaining_steps = steps - start;
        if has(ModuleTag::EngineOut) && self.route.segments.len() != remaining_steps {
            return Err(format!(
                "Engine Out requires equal route and remaining altitude spaces ({} route, {remaining_steps} altitude)",
                self.route.segments.len()
            ));
        }
        if has(ModuleTag::Trainee) || has(ModuleTag::IcyRunway) {
            self.check_module_capacity(remaining_steps)?;
        }
        Ok(())
    }

    fn check_module_capacity(&self, rounds: usize) -> Result<(), String> {
        let modules = Modules::new(&self.modules, &self.tuning, self.wind_reverse);
        if modules.trainee.is_some()
            && rounds.saturating_mul(Seat::ALL.len()) < Trainee::TOKEN_VALUES.len()
        {
            return Err("Trainee needs enough rounds to use all six tokens".to_owned());
        }

        let mut panel = Panel::base();
        modules.adapt(&mut panel);
        let dice = usize::from(self.tuning.dice_per_seat) - usize::from(modules.engine_out);
        // A Training placement substitutes a token for the die; it does not add another action.
        let capacity = |seat| {
            let mandatory = [StationKind::Attitude, StationKind::Thrust]
                .into_iter()
                .flat_map(|station| panel.station(station))
                .filter(|slot| !slot.blocked && slot.seat.allows(seat))
                .count();
            rounds.saturating_mul(dice.saturating_sub(mandatory))
        };
        let captain = capacity(Seat::Captain);
        let officer = capacity(Seat::FirstOfficer);
        let gear = panel
            .station(StationKind::Gear)
            .filter(|s| !s.blocked)
            .count();
        let flaps = panel
            .station(StationKind::Flaps)
            .filter(|s| !s.blocked)
            .count();
        let top = panel
            .station(StationKind::IcyRung)
            .filter(|s| s.seat == SeatRule::Only(Seat::Captain))
            .count();
        let bottom = panel
            .station(StationKind::IcyRung)
            .filter(|s| s.seat == SeatRule::Either)
            .count();
        let brake = usize::from(modules.icy.is_none() && !modules.engine_out);
        let captain_needed = gear + top + brake;
        let traffic: usize = self
            .route
            .segments
            .iter()
            .map(|s| usize::from(s.traffic))
            .sum();
        let comms = rounds.saturating_mul(panel.station(StationKind::Comms).count());
        let synchronisation = if gear > 0
            && self
                .chosen
                .contains(&crate::abilities::AbilityId::Synchronisation)
        {
            rounds
        } else {
            0
        };
        if captain.saturating_add(synchronisation) < captain_needed
            || officer.saturating_add(synchronisation) < flaps
            || traffic > comms
            || captain
                .saturating_add(officer)
                .saturating_add(synchronisation)
                < captain_needed + flaps + bottom + traffic
        {
            let module = if modules.icy.is_some() {
                "Icy Runway"
            } else {
                "Trainee"
            };
            return Err(format!(
                "{module}: too few usable dice or Comms spaces for landing requirements and initial traffic"
            ));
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
            if profile.steps.iter().filter(|step| step.retry).count()
                > usize::from(RETRY_TOKEN_LIMIT)
            {
                return Err(invalid(
                    &profile.id,
                    "an altitude track can have at most 3 Retry tokens",
                ));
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
