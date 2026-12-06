//! Scripted checks of the round structure.

use rand::SeedableRng;
use tabletop_core::{Engine, EngineError, GameRng};

use super::*;
use crate::data::ModuleTag;
use crate::outcome::WinFailure;
use crate::testing::{CPT, FO, act, core, ctx, hand, placing, put, rng, scenario, segment, slot};
use crate::types::DieId;
use crate::types::StationKind::{Attitude, Brakes, Comms, Flaps, Focus, Gear, Thrust};

#[test]
fn scenario_identity_is_public_and_older_views_remain_readable()
-> Result<(), Box<dyn std::error::Error>> {
    let scenario =
        crate::Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))?
            .scenario("YUL")?;
    let (engine, _) = Engine::<GlidePath>::new(scenario, 1)?;
    let view = engine.view(CPT);
    assert_eq!(view.scenario_id, "YUL");
    let encoded = ron::to_string(&view)?;
    let field = format!("scenario_id:{:?},", view.scenario_id);
    assert!(encoded.contains(&field));
    let old = encoded.replacen(&field, "", 1);
    let decoded: CockpitView = ron::from_str(&old)?;
    assert_eq!(decoded.scenario_id, "");
    Ok(())
}

#[test]
fn briefing_waits_for_both_then_rolls() -> Result<(), EngineError<RuleError>> {
    let scenario = scenario(vec![segment(0), segment(0)], 3);
    let (mut engine, _) = Engine::<GlidePath>::new(scenario, 1).map_err(EngineError::Rules)?;
    assert_eq!(engine.status(), Status::Awaiting(vec![CPT, FO]));
    engine.submit(FO, Action::Ready, Duration::ZERO)?;
    assert_eq!(engine.status(), Status::Awaiting(vec![CPT]));
    let events = engine.submit(CPT, Action::Ready, Duration::ZERO)?;
    assert!(
        events
            .iter()
            .any(|e| matches!(e.event, Event::DiceRolled { seat: CPT, .. }))
    );
    assert_eq!(engine.status(), Status::Awaiting(vec![CPT]));
    assert_eq!(engine.state().core.hands.get(FO).len(), 4);
    Ok(())
}

#[test]
fn turns_alternate_and_skip_a_pilot_without_dice() -> Result<(), RuleError> {
    let mut game = placing(
        core(vec![segment(0), segment(0), segment(0)], 3),
        &[3, 3],
        &[3],
    );
    put(&mut game, CPT, 0, slot(Attitude, 0))?;
    assert!(matches!(game.phase, Phase::Placement { active: FO, .. }));
    put(&mut game, FO, 0, slot(Attitude, 1))?;
    // FO has no dice left: the Captain keeps playing.
    assert!(matches!(game.phase, Phase::Placement { active: CPT, .. }));
    assert_eq!(
        put(&mut game, FO, 0, slot(Thrust, 1)).map(drop),
        Err(RuleError::NotNow)
    );
    Ok(())
}

#[test]
fn retry_lets_both_pilots_reroll() -> Result<(), RuleError> {
    let mut game = placing(core(vec![segment(0), segment(0)], 3), &[1, 2], &[3]);
    assert_eq!(
        act(&mut game, CPT, Action::SpendRetry).err(),
        Some(RuleError::NoRetry)
    );
    game.core.retry = 1;
    act(&mut game, CPT, Action::SpendRetry)?;
    assert_eq!(game.status(), Status::Awaiting(vec![CPT, FO]));
    assert_eq!(
        act(
            &mut game,
            CPT,
            Action::SubmitReroll {
                dice: vec![DieId(0), DieId(0)]
            }
        )
        .err(),
        Some(RuleError::DuplicateDie(DieId(0)))
    );
    let events = act(
        &mut game,
        CPT,
        Action::SubmitReroll {
            dice: vec![DieId(1)],
        },
    )?;
    assert!(
        events
            .iter()
            .any(|e| e.audience == tabletop_core::Audience::Only(CPT))
    );
    act(&mut game, FO, Action::SubmitReroll { dice: vec![] })?;
    assert!(matches!(
        game.phase,
        Phase::Placement {
            active: CPT,
            retried: true
        }
    ));
    assert_eq!(
        act(&mut game, CPT, Action::SpendRetry).err(),
        Some(RuleError::RetryAlreadySpent)
    );
    Ok(())
}

#[test]
fn empty_controls_lose_at_the_end_of_the_round() -> Result<(), RuleError> {
    let mut game = placing(core(vec![segment(0), segment(0)], 3), &[3], &[3]);
    put(&mut game, CPT, 0, slot(Attitude, 0))?;
    put(&mut game, FO, 0, slot(Comms, 1))?;
    assert_eq!(
        game.phase,
        Phase::Finished(Outcome::Lost(LossReason::ControlsNeglected))
    );
    Ok(())
}

#[test]
fn reaching_the_ground_short_of_the_runway_loses() -> Result<(), RuleError> {
    let mut game = placing(
        core(vec![segment(0), segment(0), segment(0)], 2),
        &[3, 1],
        &[3, 1],
    );
    put(&mut game, CPT, 0, slot(Attitude, 0))?;
    put(&mut game, FO, 0, slot(Attitude, 1))?;
    put(&mut game, CPT, 1, slot(Thrust, 0))?;
    // Speed 2: no advance.
    put(&mut game, FO, 1, slot(Thrust, 1))?;
    assert_eq!(
        game.phase,
        Phase::Finished(Outcome::Lost(LossReason::ShortLanding))
    );
    Ok(())
}

#[test]
fn a_scripted_game_lands() -> Result<(), RuleError> {
    // Two segments, two rounds: fly to the runway in round 1, land in round 2.
    let mut game = placing(
        core(vec![segment(0), segment(0)], 2),
        &[3, 3, 1, 3],
        &[3, 2, 1, 2],
    );
    put(&mut game, CPT, 0, slot(Attitude, 0))?;
    put(&mut game, FO, 0, slot(Attitude, 1))?;
    put(&mut game, CPT, 1, slot(Thrust, 0))?;
    put(&mut game, FO, 1, slot(Thrust, 1))?; // speed 5: advance 1, at the runway
    put(&mut game, CPT, 2, slot(Gear, 0))?;
    put(&mut game, FO, 2, slot(Flaps, 0))?;
    put(&mut game, CPT, 3, slot(Gear, 1))?;
    put(&mut game, FO, 3, slot(Flaps, 1))?;
    assert_eq!(game.phase, Phase::Briefing { ready: vec![] });
    assert!(game.core.route.at_runway() && game.core.descent.is_final());

    act(&mut game, CPT, Action::Ready)?;
    act(&mut game, FO, Action::Ready)?;
    hand(&mut game.core, CPT, &[1, 1, 2, 6]);
    hand(&mut game.core, FO, &[1, 1, 3, 5]);
    put(&mut game, CPT, 0, slot(Attitude, 0))?;
    put(&mut game, FO, 0, slot(Attitude, 1))?;
    put(&mut game, CPT, 2, slot(Brakes, 0))?;
    put(&mut game, FO, 2, slot(Flaps, 2))?;
    put(&mut game, CPT, 3, slot(Gear, 2))?;
    put(&mut game, FO, 3, slot(Flaps, 3))?;
    put(&mut game, CPT, 1, slot(Thrust, 0))?;
    put(&mut game, FO, 1, slot(Thrust, 1))?; // final speed 2 <= brakes 2
    assert_eq!(game.phase, Phase::Finished(Outcome::Landed));
    Ok(())
}

#[test]
fn a_rough_landing_reports_what_failed() -> Result<(), RuleError> {
    let mut game = placing(core(vec![segment(0), segment(1)], 2), &[3, 4], &[3, 4]);
    game.core.route.current = 1;
    game.core.descent.current = 1;
    put(&mut game, CPT, 0, slot(Attitude, 0))?;
    put(&mut game, FO, 0, slot(Attitude, 1))?;
    put(&mut game, CPT, 1, slot(Thrust, 0))?;
    put(&mut game, FO, 1, slot(Thrust, 1))?;
    let Phase::Finished(Outcome::RoughLanding(failures)) = &game.phase else {
        return Err(RuleError::Internal("expected a rough landing"));
    };
    assert!(failures.contains(&WinFailure::TrafficRemaining));
    assert!(failures.contains(&WinFailure::GearNotDown));
    assert!(failures.contains(&WinFailure::TooFast {
        speed: 8,
        brakes: 0
    }));
    Ok(())
}

#[test]
fn leaving_loses_and_focus_slots_take_anything() -> Result<(), RuleError> {
    let mut game = placing(core(vec![segment(0), segment(0)], 3), &[6], &[1]);
    put(&mut game, CPT, 0, slot(Focus, 0))?;
    let mut rng = rng();
    let events = game.on_leave(FO, &mut ctx(&mut rng));
    assert!(events.iter().any(|e| e.event == Event::Left { seat: FO }));
    assert_eq!(
        game.phase,
        Phase::Finished(Outcome::Lost(LossReason::CrewLeft))
    );
    Ok(())
}

#[test]
fn takebacks_need_consent_and_rolls_cannot_be_taken_back() {
    let game = placing(core(vec![segment(0), segment(0)], 3), &[1], &[1]);
    assert_eq!(game.reversal(CPT, &Action::Ready), Reversal::Never);
    assert_eq!(
        game.reversal(
            CPT,
            &Action::PlaceDie {
                die: DieId(0),
                slot: slot(Comms, 0),
                focus: 0
            }
        ),
        Reversal::WithConsent
    );
}

/// Start the round as the Briefing ends, with RNG `seed`.
fn start(game: &mut GlidePath, seed: u64) -> Events<GlidePath> {
    let mut rng = GameRng::seed_from_u64(seed);
    let mut ctx = ctx(&mut rng);
    let mut fx = Fx::new(&mut ctx);
    game.start_round(&mut fx);
    fx.events
}

/// Where each traffic die rolled in `events` put its token.
fn traffic_rolls(events: &Events<GlidePath>) -> Vec<(u8, Option<usize>)> {
    events
        .iter()
        .filter_map(|e| match e.event {
            Event::TrafficRolled { roll, segment } => Some((roll, segment)),
            _ => None,
        })
        .collect()
}

#[test]
fn traffic_dice_land_ahead_up_to_the_runway_while_tokens_last() {
    let mut dicey = segment(0);
    dicey.traffic_dice = 3;
    let mut later = segment(0);
    later.traffic_dice = 5;
    let mut clamped = false;
    for seed in 0..20 {
        let route = vec![dicey.clone(), later.clone(), segment(0)];
        let mut game = placing(core(route, 3), &[], &[]);
        let rolls = traffic_rolls(&start(&mut game, seed));
        // Only the segment the plane is on rolls; a roll of n lands n - 1 ahead, at most on
        // the runway.
        assert_eq!(rolls.len(), 3);
        for (roll, segment) in rolls {
            assert!((2..=5).contains(&roll));
            assert_eq!(segment, Some(usize::from(roll - 1).min(2)), "seed {seed}");
            clamped |= roll > 3;
        }
        assert_eq!(game.core.route.traffic(), 3);
    }
    assert!(clamped, "no roll reached past the runway");

    let mut game = placing(core(vec![dicey, segment(0)], 3), &[], &[]);
    game.core.traffic_supply = 1;
    let rolls = traffic_rolls(&start(&mut game, 0));
    // The last token goes; the other dice add nothing.
    assert_eq!(rolls.iter().filter(|(_, s)| s.is_some()).count(), 1);
    assert_eq!(rolls.len(), 3);
    assert_eq!(
        (game.core.route.traffic(), game.core.traffic_supply),
        (1, 0)
    );
}

#[test]
fn traffic_die_faces_match_the_picture() {
    let faces: Vec<_> = (1..=6).map(round::traffic_face).collect();
    assert_eq!(faces, vec![2, 3, 3, 4, 4, 5]);

    let mut dicey = segment(0);
    dicey.traffic_dice = 3;
    let mut counts = std::collections::BTreeMap::<u8, usize>::new();
    for seed in 0..500 {
        let mut game = placing(core(vec![dicey.clone(), segment(0)], 3), &[], &[]);
        for (roll, _) in traffic_rolls(&start(&mut game, seed)) {
            *counts.entry(roll).or_default() += 1;
        }
    }
    assert_eq!(counts.values().sum::<usize>(), 1500);
    assert_eq!(counts.keys().copied().collect::<Vec<_>>(), vec![2, 3, 4, 5]);
    for face in [2, 5] {
        assert!(
            (190..=310).contains(&counts.get(&face).copied().unwrap_or(0)),
            "{counts:?}"
        );
    }
    for face in [3, 4] {
        assert!(
            (420..=580).contains(&counts.get(&face).copied().unwrap_or(0)),
            "{counts:?}"
        );
    }
}

#[test]
fn a_fault_with_no_tokens_left_opens_no_window() -> Result<(), RuleError> {
    let mut faulty = scenario(vec![segment(0), segment(0)], 3);
    faulty.modules = vec![ModuleTag::SystemFaults];
    if let Some(first) = faulty.route.segments.first_mut() {
        first.events.push(RouteEvent::Fault);
    }
    let mut game = placing(Core::new(&faulty)?, &[], &[]);
    if let Some(faults) = &mut game.core.modules.faults {
        faults.hidden.clear();
    }
    game.core.abilities = Abilities {
        in_play: vec![AbilityId::Adaptation],
        ..Abilities::default()
    };
    let events = start(&mut game, 1);
    assert!(!events.iter().any(|e| matches!(
        e.event,
        Event::FaultRevealed { .. } | Event::WindowOpened { .. }
    )));
    assert!(matches!(game.phase, Phase::Placement { .. }));
    Ok(())
}

#[test]
fn holding_over_the_runway_then_thrust_overshoots() -> Result<(), RuleError> {
    let mut game = placing(core(vec![segment(0), segment(0)], 4), &[1, 1], &[1, 2]);
    game.core.route.current = 1;
    let controls = [
        (CPT, 0, slot(Attitude, 0)),
        (FO, 0, slot(Attitude, 1)),
        (CPT, 1, slot(Thrust, 0)),
        (FO, 1, slot(Thrust, 1)),
    ];
    for (seat, die, at) in controls {
        put(&mut game, seat, die, at)?;
    }
    // Speed 3: the plane circles over the runway.
    assert!(matches!(game.phase, Phase::Briefing { .. }));
    assert_eq!(game.core.route.current, 1);
    game.phase = Phase::Placement {
        active: CPT,
        retried: false,
    };
    hand(&mut game.core, CPT, &[3, 3]);
    hand(&mut game.core, FO, &[3, 3]);
    for (seat, die, at) in controls {
        put(&mut game, seat, die, at)?;
    }
    assert_eq!(
        game.phase,
        Phase::Finished(Outcome::Lost(LossReason::Overshoot))
    );
    Ok(())
}

#[test]
fn landing_tilted_is_reported() -> Result<(), RuleError> {
    let mut game = placing(core(vec![segment(0), segment(0)], 2), &[1, 1], &[2, 1]);
    game.core.route.current = 1;
    game.core.descent.current = 1;
    for (seat, die, at) in [
        (CPT, 0, slot(Attitude, 0)),
        (FO, 0, slot(Attitude, 1)),
        (CPT, 1, slot(Thrust, 0)),
        (FO, 1, slot(Thrust, 1)),
    ] {
        put(&mut game, seat, die, at)?;
    }
    let Phase::Finished(Outcome::RoughLanding(failures)) = &game.phase else {
        return Err(RuleError::Internal("expected a rough landing"));
    };
    assert!(failures.contains(&WinFailure::NotLevel { tilt: 1 }));
    Ok(())
}

#[test]
fn what_can_be_taken_back() {
    let game = placing(core(vec![segment(0), segment(0)], 3), &[1], &[1]);
    let die = DieId(0);
    for never in [
        Action::SubmitReroll { dice: vec![die] },
        Action::UseAbility(AbilityUse::Anticipation { die }),
    ] {
        assert_eq!(game.reversal(CPT, &never), Reversal::Never, "{never:?}");
    }
    for consent in [
        Action::SpendRetry,
        Action::UseAbility(AbilityUse::Adaptation { die }),
        Action::UseAbility(AbilityUse::WorkingTogether { die }),
        Action::Train {
            die,
            token_slot: slot(Attitude, 0),
        },
    ] {
        assert_eq!(
            game.reversal(CPT, &consent),
            Reversal::WithConsent,
            "{consent:?}"
        );
    }
    // In bad weather a placement rolls dice, so it stays.
    let mut stormy = core(vec![segment(0), segment(0)], 3);
    if let Some(step) = stormy.descent.steps.first_mut() {
        step.weather = vec![crate::flight::Weather::Turbulence];
    }
    let game = placing(stormy, &[1, 2], &[1]);
    let place = Action::PlaceDie {
        die,
        slot: slot(Comms, 0),
        focus: 0,
    };
    assert_eq!(game.reversal(CPT, &place), Reversal::Never);
}

#[test]
fn taking_a_placement_back_restores_both_views() -> Result<(), EngineError<RuleError>> {
    let missing = |what| EngineError::Rules(RuleError::Internal(what));
    let route = vec![segment(0), segment(0), segment(0)];
    let (mut engine, _) =
        Engine::<GlidePath>::new(scenario(route, 3), 5).map_err(EngineError::Rules)?;
    engine.submit(CPT, Action::Ready, Duration::ZERO)?;
    engine.submit(FO, Action::Ready, Duration::ZERO)?;
    let before = (engine.view(CPT), engine.view(FO));
    let die = before
        .0
        .hand
        .first()
        .map(|d| d.id)
        .ok_or(missing("no dice"))?;
    let action = before
        .0
        .placements_for(die)
        .into_iter()
        .next()
        .ok_or(missing("no placement"))?;
    engine.submit(CPT, action, Duration::ZERO)?;
    assert_ne!(engine.view(CPT), before.0);
    let keep = engine
        .undo_point(&[CPT])
        .map_err(|_| missing("cannot take back"))?;
    let (rewound, removed) = engine.rewound(keep)?;
    assert_eq!(removed.len(), 1);
    assert_eq!((rewound.view(CPT), rewound.view(FO)), before);
    Ok(())
}

#[test]
fn focus_is_offered_only_where_it_changes_something() {
    let mut state = core(vec![segment(0), segment(0)], 3);
    state.focus = 2;
    let mut game = placing(state, &[1, 4], &[3]);
    let view = game.view(CPT);
    let (one, four) = (DieId(0), DieId(1));
    // Fits as it is: no Focus on stations where the value then does nothing.
    assert_eq!(view.focus_choices(one, slot(Gear, 0)), vec![0]);
    assert_eq!(view.focus_choices(four, slot(Focus, 0)), vec![0]);
    // Doesn't fit: only the cheapest Focus that makes it fit (3-4 from a 1).
    assert_eq!(view.focus_choices(one, slot(Gear, 1)), vec![2]);
    // The value counts on the controls and Comms: every legal adjustment.
    assert_eq!(
        view.focus_choices(four, slot(Attitude, 0)),
        vec![-2, -1, 0, 1, 2]
    );
    assert_eq!(view.focus_choices(one, slot(Comms, 0)), vec![0, 1, 2]);
    // The engine refuses needless Focus too.
    let needless = Action::PlaceDie {
        die: one,
        slot: slot(Gear, 0),
        focus: 1,
    };
    assert_eq!(
        act(&mut game, CPT, needless).err(),
        Some(RuleError::NeedlessFocus)
    );
}
