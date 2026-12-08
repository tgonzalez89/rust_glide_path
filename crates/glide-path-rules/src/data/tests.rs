//! Loading and checking the bundled data.

use super::*;
use crate::types::Seat;

fn route(id: &str, segments: Vec<SegmentDef>) -> RouteDef {
    RouteDef {
        id: id.to_owned(),
        name: id.to_owned(),
        traffic_marker: crate::flight::TrafficMarker::Airplane,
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
        tier: Tier::Routine,
        route: route.to_owned(),
        profile: profile.to_owned(),
        modules: Vec::new(),
        wind_reverse: false,
        late_clearance_offset: 1,
        abilities: 0,
        extra_traffic: Vec::new(),
    }
}

fn plain() -> Vec<SegmentDef> {
    vec![SegmentDef::default(), SegmentDef::default()]
}

#[test]
fn bundled_data_loads_and_every_scenario_resolves() -> Result<(), DataError> {
    let catalogue = Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))?;
    let scenarios = catalogue.scenarios();
    assert_ne!(scenarios.len(), 0);
    for info in scenarios {
        let scenario = catalogue.scenario(&info.id)?;
        assert!(scenario.route.segments.len() >= 2);
    }
    let ids: Vec<String> = catalogue.scenarios().into_iter().map(|s| s.id).collect();
    let expected: Vec<String> = (0..=14).map(|n| format!("S{n:02}")).collect();
    assert_eq!(ids.get(..expected.len()), Some(expected.as_slice()));
    assert_eq!(ids.len(), expected.len() + 55);
    Ok(())
}

#[test]
fn bundled_route_and_scenario_filenames_match_ids() -> Result<(), Box<dyn std::error::Error>> {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"));
    for entry in std::fs::read_dir(root.join("routes"))? {
        let path = entry?.path();
        let definition: RouteDef = ron::from_str(&std::fs::read_to_string(&path)?)?;
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some(format!("{}.ron", definition.id).as_str())
        );
    }
    for entry in std::fs::read_dir(root.join("scenarios"))? {
        let path = entry?.path();
        let definition: ScenarioDef = ron::from_str(&std::fs::read_to_string(&path)?)?;
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some(format!("{}.ron", definition.id).as_str())
        );
    }
    Ok(())
}

#[test]
fn scenarios_sharing_a_route_can_have_different_difficulties() -> Result<(), DataError> {
    let easy = scenario("easy", "R", "P");
    let mut hard = scenario("hard", "R", "P");
    hard.tier = Tier::Legendary;
    hard.abilities = 1;
    let catalogue = Catalogue::new(
        vec![route("R", plain())],
        vec![profile("P", 2)],
        vec![easy, hard],
    )?;
    let easy = catalogue.scenario("easy")?;
    let hard = catalogue.scenario("hard")?;
    assert_eq!(easy.route, hard.route);
    assert_eq!((easy.tier, hard.tier), (Tier::Routine, Tier::Legendary));
    let tiers: Vec<_> = catalogue.scenarios().iter().map(|info| info.tier).collect();
    assert_eq!(tiers, [Tier::Routine, Tier::Legendary]);
    Ok(())
}

#[test]
fn scenario_definitions_require_a_difficulty() {
    let missing = r#"(id: "S", name: "Scenario", route: "R", profile: "P")"#;
    assert!(ron::from_str::<ScenarioDef>(missing).is_err());
}

/// Record each space in the same runway-to-start order used by the source artwork.
fn artwork_space(segment: &Segment) -> String {
    use crate::flight::RouteEvent;

    let faults = segment
        .events
        .iter()
        .filter(|event| **event == RouteEvent::Fault)
        .count();
    let silence = segment
        .events
        .iter()
        .filter(|event| **event == RouteEvent::RadioSilence)
        .count();
    let heading = segment.heading.as_ref().map_or_else(
        || "-".to_owned(),
        |allowed| {
            (-2..=2)
                .map(|tilt| if allowed.contains(&tilt) { 'o' } else { 'X' })
                .collect()
        },
    );
    format!(
        "{}{}{}{}:{heading}",
        segment.traffic, segment.traffic_dice, faults, silence
    )
}

#[test]
fn artwork_scenarios_match_the_transcribed_reference() -> Result<(), Box<dyn std::error::Error>> {
    let catalogue = Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))?;
    let reference = include_str!("../../tests/fixtures/approach-tracks.txt");
    let mut count = 0;
    for line in reference.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<_> = line.split('|').collect();
        let [
            asset,
            airport,
            id,
            tier,
            profile,
            abilities,
            modules,
            headwind,
            marker,
            spaces,
        ] = fields.as_slice()
        else {
            return Err(format!("invalid reference: {line}").into());
        };
        let scenario = catalogue.scenario(id)?;
        assert_eq!(scenario.route.id, *id);
        assert!(scenario.route.name.starts_with(&format!("{airport} (")));
        assert_eq!(scenario.name, scenario.route.name);
        assert_eq!(format!("{:?}", scenario.tier), *tier, "{asset}");
        assert_eq!(scenario.descent.id, *profile, "{asset}");
        assert_eq!(scenario.abilities.to_string(), *abilities, "{asset}");
        assert_eq!(scenario.wind_reverse.to_string(), *headwind, "{asset}");
        assert_eq!(
            format!("{:?}", scenario.route.traffic_marker),
            *marker,
            "{asset}"
        );
        let actual_modules = scenario
            .modules
            .iter()
            .map(|module| format!("{module:?}"))
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(actual_modules, *modules, "{asset}");
        if scenario.modules.contains(&ModuleTag::LateClearance) {
            let core = crate::state::Core::new(&scenario)?;
            assert_eq!(
                core.descent.step().map(|step| step.altitude),
                Some(5000),
                "{asset}"
            );
        }
        let actual_spaces = scenario
            .route
            .segments
            .iter()
            .rev()
            .map(artwork_space)
            .collect::<Vec<_>>()
            .join(" ");
        assert_eq!(actual_spaces, *spaces, "{asset}");
        count += 1;
    }
    assert_eq!(count, 55);
    Ok(())
}

#[test]
fn altitude_profiles_match_the_six_track_images() -> Result<(), DataError> {
    use crate::flight::Weather::{LowVisibility, Turbulence};

    let catalogue = Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))?;
    // Image columns, from left to right. Bits: turbulence = 1, low visibility = 2.
    let profiles = [
        ("Calm", vec![6000, 2000], [0, 0, 0, 0, 0, 0, 0]),
        ("Brisk", vec![6000], [0, 0, 0, 0, 0, 0, 0]),
        ("Fogbank", vec![6000, 2000], [0, 0, 2, 2, 2, 2, 0]),
        ("Turbulent", vec![6000, 2000], [0, 1, 1, 1, 1, 0, 0]),
        ("Squall", vec![6000], [0, 1, 1, 2, 2, 2, 0]),
        ("Tempest", vec![6000], [0, 1, 1, 3, 3, 0, 2]),
    ];
    for (id, retries, weather) in profiles {
        let profile = catalogue.profile(id).ok_or_else(|| DataError::Unknown {
            id: id.to_owned(),
            what: "profile",
            target: id.to_owned(),
        })?;
        assert_eq!(profile.steps.len(), 7, "{id}");
        for (index, ((step, altitude), weather)) in profile
            .steps
            .iter()
            .zip([6000, 5000, 4000, 3000, 2000, 1000, 0])
            .zip(weather)
            .enumerate()
        {
            let first = if index % 2 == 0 {
                Seat::Captain
            } else {
                Seat::FirstOfficer
            };
            let mut expected = Vec::new();
            if weather & 1 != 0 {
                expected.push(Turbulence);
            }
            if weather & 2 != 0 {
                expected.push(LowVisibility);
            }
            assert_eq!(step.altitude, altitude, "{id} step {index}");
            assert_eq!(step.first, first, "{id} at {altitude}");
            assert_eq!(
                step.retry,
                retries.contains(&altitude),
                "{id} at {altitude}"
            );
            assert_eq!(step.weather, expected, "{id} at {altitude}");
        }
    }
    Ok(())
}

#[test]
fn games_refuse_scenarios_that_bundled_data_would_reject() -> Result<(), DataError> {
    type Break = fn(&mut Scenario);
    let good = Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))?
        .scenario("S01")?;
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
        ("chosen", |s| s.chosen = vec![AbilityId::Adaptation]),
        ("clash", |s| {
            s.modules = vec![ModuleTag::Fuel, ModuleTag::FuelLeak];
        }),
        ("wind reverse without wind", |s| s.wind_reverse = true),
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
        ("wind", |s| s.tuning.wind_values.clear()),
        ("wind out of range", |s| {
            s.tuning.wind_values = vec![i8::MIN];
        }),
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
    let scenarios =
        Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))?.scenarios();
    let used = |tag: ModuleTag| scenarios.iter().any(|s| s.modules.contains(&tag));
    // The match makes a new module fail to compile here until it is listed.
    let all = [
        ModuleTag::Fuel,
        ModuleTag::FuelLeak,
        ModuleTag::Trainee,
        ModuleTag::Wind,
        ModuleTag::IcyRunway,
        ModuleTag::SystemFaults,
        ModuleTag::RadioSilence,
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
            | ModuleTag::Wind
            | ModuleTag::IcyRunway
            | ModuleTag::SystemFaults
            | ModuleTag::RadioSilence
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
    let catalogue = Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))?;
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
            "reversed wind without module",
            one_route(plain()),
            profiles(),
            changed(|s| s.wind_reverse = true),
            invalid,
        ),
        (
            "too many abilities",
            one_route(plain()),
            profiles(),
            changed(|s| s.abilities = 3),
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
fn unused_profile_cannot_have_more_than_three_retry_tokens() {
    for count in [3, 4] {
        let mut candidate = profile("P", count);
        for step in &mut candidate.steps {
            step.retry = true;
        }
        let result = Catalogue::new(Vec::new(), vec![candidate], Vec::new());
        if count == 3 {
            assert!(result.is_ok());
        } else {
            assert!(
                matches!(result, Err(DataError::Invalid { .. }))
                    && result
                        .err()
                        .is_some_and(|error| error.to_string().contains("3 Retry tokens"))
            );
        }
    }
}

#[test]
fn physical_token_limits_reject_oversized_scenarios() -> Result<(), DataError> {
    let scenario = Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))?
        .scenario("S00")?;
    for (focus, retry, valid) in [(3, 3, true), (4, 3, false), (6, 3, false), (3, 4, false)] {
        let mut candidate = scenario.clone();
        candidate.tuning.focus_capacity = focus;
        candidate.tuning.retry_tokens = retry;
        assert_eq!(
            candidate.validate().is_ok(),
            valid,
            "{focus} Focus, {retry} Retry"
        );
    }
    Ok(())
}

#[test]
fn clashing_modules_are_rejected() -> Result<(), DataError> {
    let mut resolved =
        Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))?
            .scenario("S00")?;
    for pair in [
        [ModuleTag::Fuel, ModuleTag::FuelLeak],
        [ModuleTag::FuelLeak, ModuleTag::Fuel],
        [ModuleTag::EngineOut, ModuleTag::Fuel],
        [ModuleTag::Fuel, ModuleTag::EngineOut],
        [ModuleTag::EngineOut, ModuleTag::FuelLeak],
        [ModuleTag::FuelLeak, ModuleTag::EngineOut],
        [ModuleTag::EngineOut, ModuleTag::Wind],
        [ModuleTag::Wind, ModuleTag::EngineOut],
    ] {
        let mut both = scenario("S", "R", "P");
        both.modules = pair.to_vec();
        let clash = Catalogue::new(vec![route("R", plain())], vec![profile("P", 2)], vec![both]);
        assert!(matches!(clash, Err(DataError::Invalid { .. })), "{pair:?}");
        resolved.modules = pair.to_vec();
        assert!(
            resolved
                .validate()
                .is_err_and(|error| pair.iter().all(|tag| error.contains(&format!("{tag:?}")))),
            "{pair:?}"
        );
        assert!(
            matches!(
                crate::state::Core::new(&resolved),
                Err(crate::outcome::RuleError::BadScenario(_))
            ),
            "{pair:?}"
        );
    }

    for tag in [ModuleTag::Fuel, ModuleTag::FuelLeak, ModuleTag::EngineOut] {
        let mut definition = scenario("S", "R", "P");
        definition.modules.push(tag);
        let catalogue = Catalogue::new(
            vec![route("R", plain())],
            vec![profile("P", 2)],
            vec![definition],
        )?;
        assert_eq!(catalogue.scenario("S")?.modules, vec![tag]);
        assert!(matches!(
            catalogue.scenario("X"),
            Err(DataError::NoSuchScenario(_))
        ));
    }
    Ok(())
}

#[test]
fn engine_out_requires_at_least_two_dice_per_pilot() -> Result<(), DataError> {
    let mut resolved =
        Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))?
            .scenario("S11")?;
    resolved.modules = vec![ModuleTag::EngineOut];
    resolved.tuning.dice_per_seat = 1;
    resolved.tuning.low_visibility_hand = 1;
    assert!(
        resolved
            .validate()
            .is_err_and(|e| e.contains("at least two dice"))
    );
    resolved.tuning.dice_per_seat = 2;
    assert_eq!(resolved.validate(), Ok(()));
    Ok(())
}

#[test]
fn route_events_and_modules_require_each_other() -> Result<(), DataError> {
    use crate::flight::RouteEvent;

    for event in RouteEvent::ALL {
        let module = event.required_module();
        let mut segments = plain();
        if let Some(last) = segments.last_mut() {
            last.events.push(event);
        }
        let mut definition = scenario("S", "R", "P");
        let missing_module = Catalogue::new(
            vec![route("R", segments.clone())],
            vec![profile("P", 3)],
            vec![definition.clone()],
        );
        assert!(
            matches!(missing_module, Err(DataError::Invalid { ref problem, .. })
                    if problem.contains(&format!("{event:?}")) && problem.contains(&format!("{module:?}")))
        );
        definition.modules.push(module);
        let missing_event = Catalogue::new(
            vec![route("R", plain())],
            vec![profile("P", 3)],
            vec![definition.clone()],
        );
        assert!(
            matches!(missing_event, Err(DataError::Invalid { ref problem, .. })
                    if problem.contains(&format!("{event:?}")) && problem.contains(&format!("{module:?}")))
        );
        let catalogue = Catalogue::new(
            vec![route("R", segments)],
            vec![profile("P", 3)],
            vec![definition],
        )?;
        let mut resolved = catalogue.scenario("S")?;
        assert!(crate::state::Core::new(&resolved).is_ok());
        resolved.modules.clear();
        assert!(resolved.validate().is_err());
        assert!(crate::state::Core::new(&resolved).is_err());
        resolved.modules.push(module);
        for segment in &mut resolved.route.segments {
            segment.events.clear();
        }
        assert!(resolved.validate().is_err());
        assert!(crate::state::Core::new(&resolved).is_err());
    }
    let mut segments = plain();
    if let Some(first) = segments.first_mut() {
        first.events = RouteEvent::ALL.to_vec();
    }
    let mut definition = scenario("S", "R", "P");
    definition.modules = vec![ModuleTag::SystemFaults, ModuleTag::RadioSilence];
    assert!(
        Catalogue::new(
            vec![route("R", segments)],
            vec![profile("P", 3)],
            vec![definition],
        )
        .is_ok()
    );
    let catalogue = Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))?;
    assert!(
        catalogue
            .scenario("S10")?
            .modules
            .contains(&ModuleTag::SystemFaults)
    );
    for id in ["S09", "S14"] {
        assert!(
            catalogue
                .scenario(id)?
                .modules
                .contains(&ModuleTag::RadioSilence)
        );
    }
    Ok(())
}

#[test]
fn scenarios_reject_removed_fault_selection() -> Result<(), Box<dyn std::error::Error>> {
    let definition =
        r#"(id: "X", name: "X", tier: Routine, route: "R", profile: "P", faults: [F1])"#;
    assert!(ron::from_str::<ScenarioDef>(definition).is_err());
    let scenario = Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))?
        .scenario("S12")?;
    let encoded = ron::to_string(&scenario)?;
    let old = format!("{},faults:[F1])", encoded.trim_end_matches(')'));
    assert!(ron::from_str::<Scenario>(&old).is_err());
    Ok(())
}

#[test]
fn wind_orientation_is_configurable() -> Result<(), Box<dyn std::error::Error>> {
    let source =
        r#"(id: "X", name: "X", tier: Routine, route: "R", profile: "P", modules: [Wind])"#;
    let mut definition: ScenarioDef = ron::from_str(source)?;
    assert!(!definition.wind_reverse);
    definition.wind_reverse = true;
    let encoded = ron::to_string(&definition)?;
    let definition: ScenarioDef = ron::from_str(&encoded)?;
    let catalogue = Catalogue::new(
        vec![route("R", plain())],
        vec![profile("P", 3)],
        vec![definition],
    )?;
    assert!(
        catalogue
            .scenarios()
            .first()
            .is_some_and(|s| s.wind_reverse)
    );
    let scenario = catalogue.scenario("X")?;
    assert!(scenario.wind_reverse);
    let encoded = ron::to_string(&scenario)?;
    assert_eq!(ron::from_str::<Scenario>(&encoded)?, scenario);
    let bundled = Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))?;
    for id in ["S05", "S10"] {
        assert!(!bundled.scenario(id)?.wind_reverse);
    }
    assert!(bundled.scenario("S14")?.wind_reverse);
    let old_tuning: Tuning = ron::from_str("(crosswind: [1, 0, -1])")?;
    assert_eq!(old_tuning.wind_values, vec![1, 0, -1]);
    Ok(())
}

#[test]
fn late_clearance_offset_is_configurable() -> Result<(), Box<dyn std::error::Error>> {
    let source = r#"(id: "X", name: "X", tier: Routine, route: "R", profile: "P", modules: [LateClearance])"#;
    let scenario: ScenarioDef = ron::from_str(source)?;
    assert_eq!(scenario.modules, [ModuleTag::LateClearance]);
    assert_eq!(scenario.late_clearance_offset, 1);
    let serialized = ron::to_string(&scenario)?;
    assert_eq!(ron::from_str::<ScenarioDef>(&serialized)?, scenario);
    let source = r#"(id: "X", name: "X", tier: Routine, route: "R", profile: "P", modules: [LateClearance], late_clearance_offset: 3)"#;
    let scenario: ScenarioDef = ron::from_str(source)?;
    let catalogue = Catalogue::new(
        vec![route("R", plain())],
        vec![profile("P", 5)],
        vec![scenario],
    )?;
    assert_eq!(catalogue.scenario("X")?.late_clearance_offset, 3);
    Ok(())
}

#[test]
fn late_clearance_requires_two_remaining_steps_and_a_valid_offset() -> Result<(), DataError> {
    let mut flight = Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))?
        .scenario("S00")?;
    flight.descent.steps.truncate(5);
    flight.modules = vec![ModuleTag::LateClearance];
    for offset in 1..=3 {
        flight.late_clearance_offset = offset;
        assert_eq!(flight.validate(), Ok(()), "offset {offset}");
    }
    for offset in [0, 4, 5, usize::MAX] {
        flight.late_clearance_offset = offset;
        assert!(flight.validate().is_err(), "offset {offset}");
        assert!(crate::state::Core::new(&flight).is_err());
    }
    flight.modules.clear();
    flight.late_clearance_offset = 2;
    assert!(
        flight
            .validate()
            .is_err_and(|error| error.contains("requires the Late Clearance module"))
    );
    Ok(())
}

#[test]
fn late_clearance_does_not_count_skipped_retry_tokens() -> Result<(), DataError> {
    let mut descent = profile("P", 4);
    for (index, step) in descent.steps.iter_mut().enumerate() {
        step.retry = matches!(index, 0 | 2);
    }
    let mut definition = scenario("S", "R", "P");
    definition.modules.push(ModuleTag::LateClearance);
    definition.late_clearance_offset = 2;
    let catalogue = Catalogue::new(vec![route("R", plain())], vec![descent], vec![definition])?;
    let mut resolved = catalogue.scenario("S")?;
    resolved.tuning.retry_tokens = 1;
    assert_eq!(resolved.validate(), Ok(()));

    resolved.modules.clear();
    resolved.late_clearance_offset = 1;
    assert!(resolved.validate().is_err());
    Ok(())
}

#[test]
fn engine_out_needs_matching_route_and_remaining_altitude_spaces() {
    let glide = |segments, steps| {
        let mut dead_stick = scenario("S", "R", "P");
        dead_stick.modules = vec![ModuleTag::EngineOut];
        Catalogue::new(
            vec![route("R", vec![SegmentDef::default(); segments])],
            vec![profile("P", steps)],
            vec![dead_stick],
        )
    };
    // Two segments: one round before the final one moves the plane onto the runway.
    assert!(glide(2, 2).is_ok());
    assert!(glide(4, 4).is_ok());
    assert!(matches!(glide(2, 3), Err(DataError::Invalid { .. })));
    assert!(matches!(glide(3, 2), Err(DataError::Invalid { .. })));

    let mut shortened = scenario("S", "R", "P");
    shortened.modules = vec![ModuleTag::EngineOut, ModuleTag::LateClearance];
    shortened.late_clearance_offset = 3;
    assert!(
        Catalogue::new(
            vec![route("R", plain())],
            vec![profile("P", 5)],
            vec![shortened.clone()],
        )
        .is_ok()
    );
    shortened.late_clearance_offset = 2;
    assert!(matches!(
        Catalogue::new(
            vec![route("R", plain())],
            vec![profile("P", 5)],
            vec![shortened],
        ),
        Err(DataError::Invalid { .. })
    ));
}

#[test]
fn trainee_requires_enough_rounds_even_with_late_clearance() -> Result<(), DataError> {
    let make = |steps| {
        let mut definition = scenario("S", "R", "P");
        definition.modules.push(ModuleTag::Trainee);
        Catalogue::new(
            vec![route("R", plain())],
            vec![profile("P", steps)],
            vec![definition],
        )
    };
    assert!(matches!(make(2), Err(DataError::Invalid { .. })));
    assert!(make(3).is_ok());

    let mut flight = make(5)?.scenario("S")?;
    flight.modules.push(ModuleTag::LateClearance);
    flight.late_clearance_offset = 3;
    assert!(flight.validate().is_err_and(|e| e.contains("Trainee")));
    assert!(crate::state::Core::new(&flight).is_err());
    flight.late_clearance_offset = 2;
    assert_eq!(flight.validate(), Ok(()));
    Ok(())
}

#[test]
fn icy_capacity_uses_dice_rungs_gear_and_engine_out() {
    let cases: &[(&[ModuleTag], usize, u8, usize, bool)] = &[
        (&[ModuleTag::IcyRunway], 3, 4, 4, false),
        (&[ModuleTag::IcyRunway], 4, 4, 4, true),
        (
            &[ModuleTag::IcyRunway, ModuleTag::StuckGear],
            2,
            4,
            4,
            false,
        ),
        (&[ModuleTag::IcyRunway, ModuleTag::StuckGear], 3, 4, 4, true),
        (
            &[ModuleTag::IcyRunway, ModuleTag::EngineOut],
            3,
            4,
            4,
            false,
        ),
        (&[ModuleTag::IcyRunway, ModuleTag::EngineOut], 4, 4, 4, true),
        (&[ModuleTag::IcyRunway, ModuleTag::Trainee], 3, 4, 4, false),
        (&[ModuleTag::IcyRunway, ModuleTag::Trainee], 4, 4, 4, true),
        (&[ModuleTag::IcyRunway], 2, 6, 4, true),
        (&[ModuleTag::IcyRunway], 7, 3, 4, false),
        (&[ModuleTag::IcyRunway], 8, 3, 4, true),
        (&[ModuleTag::IcyRunway], 2, 4, 1, false),
        (&[ModuleTag::IcyRunway], 3, 4, 1, true),
    ];
    for (modules, steps, dice, rungs, valid) in cases {
        let mut flight = crate::testing::scenario(crate::testing::clear(*steps), *steps);
        flight.modules = modules.to_vec();
        flight.tuning.dice_per_seat = *dice;
        flight.tuning.icy_rungs.truncate(*rungs);
        assert_eq!(
            flight.validate().is_ok(),
            *valid,
            "{modules:?}, {steps} steps, {dice} dice, {rungs} rungs"
        );
        assert_eq!(crate::state::Core::new(&flight).is_ok(), *valid);
    }
}

#[test]
fn icy_capacity_accounts_for_a_guaranteed_synchronisation() {
    let mut flight = crate::testing::scenario(crate::testing::clear(3), 3);
    flight.modules = vec![ModuleTag::IcyRunway];
    flight.abilities = 1;
    assert!(flight.validate().is_err());
    flight.chosen = vec![AbilityId::Synchronisation];
    assert!(flight.validate().is_ok());
    flight.chosen = vec![AbilityId::Control];
    assert!(flight.validate().is_err());
}

#[test]
fn module_capacity_accounts_for_initial_traffic_and_late_clearance() {
    let mut flight = crate::testing::scenario(crate::testing::clear(3), 5);
    flight.modules = vec![
        ModuleTag::IcyRunway,
        ModuleTag::StuckGear,
        ModuleTag::LateClearance,
    ];
    flight.late_clearance_offset = 2;
    assert_eq!(flight.validate(), Ok(()));
    if let Some(segment) = flight.route.segments.get_mut(1) {
        segment.traffic = 1;
    }
    assert!(flight.validate().is_err_and(|e| e.contains("traffic")));
    flight.late_clearance_offset = 1;
    assert_eq!(flight.validate(), Ok(()));

    let mut trainee = crate::testing::scenario(crate::testing::clear(2), 7);
    trainee.modules.push(ModuleTag::Trainee);
    trainee.tuning.dice_per_seat = 2;
    assert!(trainee.validate().is_err_and(|e| e.contains("Trainee")));
    trainee.tuning.dice_per_seat = 3;
    assert_eq!(trainee.validate(), Ok(()));
}

#[test]
fn wind_and_trainee_scenario_capacity_is_checked() {
    let mut flight = crate::testing::scenario(crate::testing::clear(3), 3);
    flight.modules = vec![ModuleTag::Wind, ModuleTag::Trainee];
    assert_eq!(flight.validate(), Ok(()));
    flight.tuning.dice_per_seat = 3;
    assert!(
        flight
            .validate()
            .is_err_and(|error| error.contains("too few"))
    );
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
