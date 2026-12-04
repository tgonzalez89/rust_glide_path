//! Loading and checking the bundled data.

use super::*;
use crate::types::Seat;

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
        faults: Vec::new(),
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
    let ids: Vec<String> = catalogue.scenarios().into_iter().map(|s| s.id).collect();
    let expected: Vec<String> = (0..=14).map(|n| format!("S{n:02}")).collect();
    assert_eq!(ids, expected);
    Ok(())
}

#[test]
fn games_refuse_scenarios_that_bundled_data_would_reject() -> Result<(), DataError> {
    type Break = fn(&mut Scenario);
    let good = Catalogue::bundled()?.scenario("S01")?;
    assert_eq!(good.validate(), Ok(()));
    let breaks: Vec<(&str, Break)> = vec![
        ("empty heading", |s| {
            if let Some(seg) = s.route.segments.get_mut(1) {
                seg.heading = Some(Vec::new());
            }
        }),
        ("heading beyond", |s| {
            if let Some(seg) = s.route.segments.get_mut(1) {
                seg.heading = Some(vec![5]);
            }
        }),
        ("traffic", |s| {
            if let Some(seg) = s.route.segments.get_mut(1) {
                seg.traffic = 40;
            }
        }),
        ("short route", |s| s.route.segments.truncate(1)),
        ("short descent", |s| s.descent.steps.truncate(1)),
        ("abilities", |s| s.abilities = 3),
        ("chosen", |s| s.chosen = vec![AbilityId::CalmVoice]),
        ("clash", |s| {
            s.modules = vec![ModuleTag::Crosswind, ModuleTag::Headwind];
        }),
        ("faults", |s| s.faults = vec![FaultId::F1]),
        ("engine out", |s| {
            s.route.segments.pop();
            s.modules = vec![ModuleTag::EngineOut];
        }),
        ("late clearance", |s| {
            s.descent.steps.truncate(2);
            s.modules = vec![ModuleTag::LateClearance];
        }),
        ("dice", |s| s.tuning.dice_per_seat = 40),
        ("low visibility", |s| s.tuning.low_visibility_hand = 0),
        ("tilt", |s| s.tuning.max_tilt = -1),
        ("wind", |s| s.tuning.crosswind.clear()),
        ("rungs", |s| s.tuning.icy_rungs = vec![9]),
        ("timer", |s| s.tuning.round_seconds = 0),
    ];
    for (what, break_it) in breaks {
        let mut scenario = good.clone();
        break_it(&mut scenario);
        assert!(scenario.validate().is_err(), "{what}");
        assert!(
            matches!(
                crate::state::Core::new(&scenario),
                Err(crate::outcome::RuleError::BadScenario(_))
            ),
            "{what}"
        );
    }
    Ok(())
}

#[test]
fn the_network_id_carries_the_rules_version() {
    assert_eq!(
        crate::NETWORK_ID,
        format!("{}/{}", crate::GAME_ID, crate::RULES_VERSION)
    );
}

#[test]
fn every_module_is_in_a_bundled_scenario() -> Result<(), DataError> {
    let scenarios = Catalogue::bundled()?.scenarios();
    let used = |tag: ModuleTag| scenarios.iter().any(|s| s.modules.contains(&tag));
    // The match makes a new module fail to compile here until it is listed.
    let all = [
        ModuleTag::Fuel,
        ModuleTag::FuelLeak,
        ModuleTag::Trainee,
        ModuleTag::Crosswind,
        ModuleTag::Headwind,
        ModuleTag::IcyRunway,
        ModuleTag::SystemFaults,
        ModuleTag::Timer,
        ModuleTag::StuckGear,
        ModuleTag::EngineOut,
        ModuleTag::LateClearance,
    ];
    for tag in all {
        match tag {
            ModuleTag::Fuel
            | ModuleTag::FuelLeak
            | ModuleTag::Trainee
            | ModuleTag::Crosswind
            | ModuleTag::Headwind
            | ModuleTag::IcyRunway
            | ModuleTag::SystemFaults
            | ModuleTag::Timer
            | ModuleTag::StuckGear
            | ModuleTag::EngineOut
            | ModuleTag::LateClearance => assert!(used(tag), "no scenario uses {tag:?}"),
        }
    }
    // Abilities are dealt at random, so any scenario with two exercises them all over time.
    assert!(scenarios.iter().any(|s| s.abilities == 2));
    Ok(())
}

#[test]
fn every_route_profile_and_extra_rule_is_in_a_bundled_scenario() -> Result<(), DataError> {
    let catalogue = Catalogue::bundled()?;
    let defs = &catalogue.scenarios;
    for route in &catalogue.routes {
        assert!(
            defs.iter().any(|s| s.route == route.id),
            "no scenario flies {}",
            route.id
        );
    }
    for profile in &catalogue.profiles {
        assert!(
            defs.iter().any(|s| s.profile == profile.id),
            "no scenario uses {}",
            profile.id
        );
    }
    assert!(defs.iter().any(|s| !s.extra_traffic.is_empty()));
    assert!(defs.iter().any(|s| !s.faults.is_empty()));
    Ok(())
}

type Check = fn(&DataError) -> bool;
type Case = (
    &'static str,
    Vec<RouteDef>,
    Vec<ProfileDef>,
    Vec<ScenarioDef>,
    Check,
);

fn invalid(error: &DataError) -> bool {
    matches!(error, DataError::Invalid { .. })
}

fn one_route(segments: Vec<SegmentDef>) -> Vec<RouteDef> {
    vec![route("R", segments)]
}

fn profiles() -> Vec<ProfileDef> {
    vec![profile("P", 2)]
}

/// Broken routes and profiles, clashing ids and missing references.
fn broken_definitions() -> Vec<Case> {
    let segment = |traffic, heading| SegmentDef {
        traffic,
        heading,
        ..SegmentDef::default()
    };
    vec![
        (
            "short route",
            one_route(vec![SegmentDef::default()]),
            vec![],
            vec![],
            invalid,
        ),
        (
            "heading beyond the tilt limit",
            one_route(vec![segment(0, Some(vec![3])), SegmentDef::default()]),
            vec![],
            vec![],
            invalid,
        ),
        (
            "empty heading",
            one_route(vec![segment(0, Some(vec![])), SegmentDef::default()]),
            vec![],
            vec![],
            invalid,
        ),
        (
            "more traffic than tokens",
            one_route(vec![segment(13, None), SegmentDef::default()]),
            vec![],
            vec![],
            invalid,
        ),
        (
            "short profile",
            vec![],
            vec![profile("P", 1)],
            vec![],
            invalid,
        ),
        (
            "duplicate route",
            vec![route("R", plain()), route("R", plain())],
            vec![],
            vec![],
            |e| matches!(e, DataError::Duplicate { kind: "route", .. }),
        ),
        (
            "duplicate profile",
            vec![],
            vec![profile("P", 2), profile("P", 2)],
            vec![],
            |e| {
                matches!(
                    e,
                    DataError::Duplicate {
                        kind: "profile",
                        ..
                    }
                )
            },
        ),
        (
            "unknown route",
            vec![],
            profiles(),
            vec![scenario("S", "Nope", "P")],
            |e| matches!(e, DataError::Unknown { what: "route", .. }),
        ),
        (
            "unknown profile",
            one_route(plain()),
            vec![],
            vec![scenario("S", "R", "Nope")],
            |e| {
                matches!(
                    e,
                    DataError::Unknown {
                        what: "profile",
                        ..
                    }
                )
            },
        ),
    ]
}

/// Broken scenarios: clashing ids, or a resolved form that fails [`Scenario::validate`] or
/// doesn't fit its route.
fn broken_scenarios() -> Vec<Case> {
    let changed = |change: fn(&mut ScenarioDef)| {
        let mut def = scenario("S", "R", "P");
        change(&mut def);
        vec![def]
    };
    vec![
        (
            "duplicate scenario",
            one_route(plain()),
            profiles(),
            vec![scenario("S", "R", "P"), scenario("S", "R", "P")],
            |e| {
                matches!(
                    e,
                    DataError::Duplicate {
                        kind: "scenario",
                        ..
                    }
                )
            },
        ),
        (
            "extra traffic off the route",
            one_route(plain()),
            profiles(),
            changed(|s| {
                s.extra_traffic = vec![ExtraTraffic {
                    segment: 9,
                    count: 1,
                }];
            }),
            invalid,
        ),
        (
            "clashing modules",
            one_route(plain()),
            profiles(),
            changed(|s| s.modules = vec![ModuleTag::Crosswind, ModuleTag::Headwind]),
            invalid,
        ),
        (
            "too many abilities",
            one_route(plain()),
            profiles(),
            changed(|s| s.abilities = 3),
            invalid,
        ),
        (
            "faults without System Faults",
            one_route(plain()),
            profiles(),
            changed(|s| s.faults = vec![FaultId::F1]),
            invalid,
        ),
    ]
}

#[test]
fn each_broken_definition_is_rejected() {
    for (what, routes, profiles, scenarios, check) in
        broken_definitions().into_iter().chain(broken_scenarios())
    {
        let error = Catalogue::new(routes, profiles, scenarios).err();
        assert!(error.as_ref().is_some_and(check), "{what}: {error:?}");
    }
}

#[test]
fn clashing_modules_are_rejected() -> Result<(), DataError> {
    let mut both = scenario("S", "R", "P");
    both.modules = vec![ModuleTag::Fuel, ModuleTag::FuelLeak];
    let clash = Catalogue::new(vec![route("R", plain())], vec![profile("P", 2)], vec![both]);
    assert!(matches!(clash, Err(DataError::Invalid { .. })));

    let mut stray = scenario("S", "R", "P");
    stray.faults = vec![FaultId::F1];
    let faults = Catalogue::new(
        vec![route("R", plain())],
        vec![profile("P", 2)],
        vec![stray],
    );
    assert!(matches!(faults, Err(DataError::Invalid { .. })));

    let mut fuel = scenario("S", "R", "P");
    fuel.modules.push(ModuleTag::Fuel);
    let catalogue = Catalogue::new(vec![route("R", plain())], vec![profile("P", 2)], vec![fuel])?;
    assert_eq!(catalogue.scenario("S")?.modules, vec![ModuleTag::Fuel]);
    assert!(matches!(
        catalogue.scenario("X"),
        Err(DataError::NoSuchScenario(_))
    ));
    Ok(())
}

#[test]
fn engine_out_needs_a_route_as_long_as_its_rounds() {
    let glide = |steps| {
        let mut dead_stick = scenario("S", "R", "P");
        dead_stick.modules = vec![ModuleTag::EngineOut];
        Catalogue::new(
            vec![route("R", plain())],
            vec![profile("P", steps)],
            vec![dead_stick],
        )
    };
    // Two segments: one round before the final one moves the plane onto the runway.
    assert!(glide(2).is_ok());
    assert!(matches!(glide(3), Err(DataError::Invalid { .. })));
}

#[test]
fn extra_traffic_is_placed() -> Result<(), DataError> {
    let mut busy = scenario("S", "R", "P");
    busy.extra_traffic.push(ExtraTraffic {
        segment: 1,
        count: 2,
    });
    let catalogue = Catalogue::new(vec![route("R", plain())], vec![profile("P", 2)], vec![busy])?;
    let scenario = catalogue.scenario("S")?;
    assert_eq!(scenario.route.traffic(), 2);
    Ok(())
}
