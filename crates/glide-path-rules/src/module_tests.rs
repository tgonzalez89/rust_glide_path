//! Scripted checks of each module (rules §8).

use std::time::Duration;

use tabletop_core::{Ctx, Engine, EngineError, Game, Status};

use crate::data::{ModuleTag, Scenario};
use crate::events::Event;
use crate::flight::{RouteEvent, Segment, Weather};
use crate::game::{Action, GlidePath, Phase, Window};
use crate::modules::{FaultId, Trainee};
use crate::outcome::{LossReason, Outcome, RuleError, WinFailure};
use crate::panel::{Placed, Slot};
use crate::state::Core;
use crate::testing::{CPT, FO, act, hand, has, placing, put, rng, scenario, segment, slot};
use crate::types::StationKind::{
    Attitude, Comms, Flaps, Focus, Fuel, Gear, IcyRung, Thrust, Training,
};
use crate::types::{DieId, SeatRule, ValueSet};

fn with(mut scenario: Scenario, modules: &[ModuleTag]) -> Scenario {
    scenario.modules = modules.to_vec();
    scenario
}

/// A game of `scenario` in Placement (Captain first) with chosen hands.
fn flying(scenario: &Scenario, cpt: &[u8], fo: &[u8]) -> Result<GlidePath, RuleError> {
    Ok(placing(Core::new(scenario)?, cpt, fo))
}

fn plain(segments: usize, steps: usize) -> Scenario {
    scenario((0..segments).map(|_| segment(0)).collect(), steps)
}

fn plain_with_fault(segments: usize, steps: usize) -> Scenario {
    let mut scenario = plain(segments, steps);
    if let Some(last) = scenario.route.segments.last_mut() {
        last.events.push(RouteEvent::Fault);
    }
    scenario
}

/// Fault `fault` revealed and active.
fn activate(game: &mut GlidePath, fault: FaultId) {
    if let Some(faults) = &mut game.core.modules.faults {
        faults.hidden.retain(|f| *f != fault);
        faults.active.push(fault);
    }
    let (seat, value) = fault.cleared_by();
    let id = fault.slot();
    game.core.panel.slots.push(Slot::new(
        id.station,
        id.index,
        seat,
        ValueSet::of(&[value]),
    ));
}

/// A game of `scenario` in its final round, on the runway, with chosen hands.
fn landing(scenario: &Scenario, cpt: &[u8], fo: &[u8]) -> Result<GlidePath, RuleError> {
    let mut game = flying(scenario, cpt, fo)?;
    game.core.route.current = game.core.route.runway();
    game.core.descent.current = game.core.descent.ground();
    Ok(game)
}

/// Each pilot's dice #0 on Attitude, then #1 on Thrust, Captain first.
fn controls(game: &mut GlidePath) -> Result<(), RuleError> {
    for (seat, die, at) in [
        (CPT, 0, slot(Attitude, 0)),
        (FO, 0, slot(Attitude, 1)),
        (CPT, 1, slot(Thrust, 0)),
        (FO, 1, slot(Thrust, 1)),
    ] {
        put(game, seat, die, at)?;
    }
    Ok(())
}

/// Gear down and flaps out, as if done in earlier rounds.
fn configured(game: &mut GlidePath) {
    for target in &mut game.core.panel.slots {
        if matches!(target.id.station, Gear | Flaps) {
            target.deployed = true;
        }
    }
}

fn set_fuel(game: &mut GlidePath, level: i16) {
    if let Some(fuel) = &mut game.core.modules.fuel {
        fuel.level = level;
    }
}

fn fuel(game: &GlidePath) -> i16 {
    game.core.modules.fuel.as_ref().map_or(0, |f| f.level)
}

#[test]
fn fuel_burns_on_its_slot_and_without_it() -> Result<(), RuleError> {
    let scenario = with(plain(3, 4), &[ModuleTag::Fuel]);
    let mut game = flying(&scenario, &[3, 2], &[3, 1])?;
    put(&mut game, CPT, 1, slot(Fuel, 0))?;
    assert_eq!(fuel(&game), 18);
    put(&mut game, FO, 0, slot(Attitude, 1))?;
    put(&mut game, CPT, 0, slot(Attitude, 0))?;
    put(&mut game, FO, 1, slot(Comms, 1))?;
    // Thrust is empty: the crew loses before any penalty matters.
    assert_eq!(
        game.phase,
        Phase::Finished(Outcome::Lost(LossReason::ControlsNeglected))
    );

    let mut starved = flying(&scenario, &[3, 1], &[3, 1])?;
    for (seat, die, at) in [
        (CPT, 0, slot(Attitude, 0)),
        (FO, 0, slot(Attitude, 1)),
        (CPT, 1, slot(Thrust, 0)),
        (FO, 1, slot(Thrust, 1)),
    ] {
        put(&mut starved, seat, die, at)?;
    }
    // Nothing on the Fuel slot this round: the penalty.
    assert_eq!(fuel(&starved), 14);
    if let Some(fuel) = &mut starved.core.modules.fuel {
        fuel.level = 5;
    }
    starved.phase = Phase::Placement {
        active: CPT,
        retried: false,
    };
    hand(&mut starved.core, CPT, &[3, 1]);
    hand(&mut starved.core, FO, &[3, 1]);
    put(&mut starved, CPT, 0, slot(Attitude, 0))?;
    put(&mut starved, FO, 0, slot(Attitude, 1))?;
    put(&mut starved, CPT, 1, slot(Thrust, 0))?;
    put(&mut starved, FO, 1, slot(Thrust, 1))?;
    assert_eq!(
        starved.phase,
        Phase::Finished(Outcome::Lost(LossReason::OutOfFuel))
    );
    Ok(())
}

#[test]
fn a_fuel_leak_burns_thrust_difference_plus_one() -> Result<(), RuleError> {
    let scenario = with(plain(3, 3), &[ModuleTag::FuelLeak]);
    let mut game = flying(&scenario, &[3, 2], &[3, 5])?;
    assert_eq!(
        put(&mut game, CPT, 1, slot(Fuel, 0)).err(),
        Some(RuleError::Blocked(slot(Fuel, 0)))
    );
    put(&mut game, CPT, 0, slot(Attitude, 0))?;
    put(&mut game, FO, 0, slot(Attitude, 1))?;
    put(&mut game, CPT, 1, slot(Thrust, 0))?;
    put(&mut game, FO, 1, slot(Thrust, 1))?;
    // |2 - 5| + 1, and no end-of-round penalty.
    assert_eq!(fuel(&game), 16);
    assert!(matches!(game.phase, Phase::Briefing { .. }));

    let mut even = flying(&scenario, &[3, 2], &[4, 2])?;
    controls(&mut even)?;
    assert_eq!(fuel(&even), 19);
    Ok(())
}

#[test]
fn trainees_place_tokens_from_their_end() -> Result<(), RuleError> {
    let scenario = with(plain(3, 3), &[ModuleTag::Trainee]);
    let mut game = flying(&scenario, &[1, 4], &[3])?;
    if let Some(trainee) = &mut game.core.modules.trainee {
        trainee.row = vec![1, 2, 3, 4, 5, 6];
    }
    let train = |die, token_slot| Action::Train {
        die: DieId(die),
        token_slot,
    };
    // A 1 cannot train while the Captain's next token is a 1.
    assert_eq!(
        act(&mut game, CPT, train(0, slot(Attitude, 0))).err(),
        Some(RuleError::CannotTrain)
    );
    assert_eq!(
        act(&mut game, CPT, train(1, slot(Focus, 0))).err(),
        Some(RuleError::TokenNotAllowed(slot(Focus, 0)))
    );
    assert_eq!(
        put(&mut game, CPT, 1, Trainee::slot(CPT)).err(),
        Some(RuleError::TrainingNeedsToken)
    );
    let events = act(&mut game, CPT, train(1, slot(Attitude, 0)))?;
    assert!(has(
        &events,
        &Event::TokenPlaced {
            seat: CPT,
            slot: slot(Attitude, 0),
            value: 1
        }
    ));
    assert!(
        game.core
            .panel
            .slot(slot(Training, 0))
            .is_some_and(|s| s.occupant.is_some())
    );
    assert!(
        game.core
            .panel
            .slot(slot(Attitude, 0))
            .is_some_and(|s| s.occupant.is_some_and(|piece| piece.trainee_token))
    );
    assert!(
        game.core
            .panel
            .slot(slot(Training, 0))
            .is_some_and(|s| s.occupant.is_some_and(|piece| !piece.trainee_token))
    );
    assert_eq!(
        game.core.modules.trainee.as_ref().map(|t| t.row.clone()),
        Some(vec![2, 3, 4, 5, 6])
    );
    // The FO takes from the other end: the 6 on Attitude tilts toward the FO.
    act(&mut game, FO, train(0, slot(Attitude, 1)))?;
    assert_eq!(game.core.tilt, 5);
    assert_eq!(
        game.phase,
        Phase::Finished(Outcome::Lost(LossReason::Stall))
    );
    Ok(())
}

#[test]
fn trainee_tokens_left_spoil_the_landing() -> Result<(), RuleError> {
    let scenario = with(plain(2, 3), &[ModuleTag::Trainee]);
    let mut game = flying(&scenario, &[1, 1], &[1, 1])?;
    game.core.route.current = 1;
    game.core.descent.current = game.core.descent.ground();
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
    assert!(failures.contains(&WinFailure::TraineeTokensLeft { count: 6 }));
    Ok(())
}

#[test]
fn the_wind_turns_with_the_tilt_and_changes_speed() -> Result<(), RuleError> {
    let scenario = with(plain(4, 3), &[ModuleTag::Wind]);
    let mut game = flying(&scenario, &[3, 3], &[4, 3])?;
    put(&mut game, CPT, 0, slot(Attitude, 0))?;
    let events = put(&mut game, FO, 0, slot(Attitude, 1))?;
    // Tilt +1: the dial moves clockwise by one position, to +3 speed.
    assert!(has(
        &events,
        &Event::DialTurned {
            position: 1,
            modifier: 3
        }
    ));
    put(&mut game, CPT, 1, slot(Thrust, 0))?;
    let events = put(&mut game, FO, 1, slot(Thrust, 1))?;
    assert!(has(
        &events,
        &Event::SpeedResolved {
            speed: 9,
            advance: 2
        }
    ));

    let mut headwind = with(plain(4, 3), &[ModuleTag::Wind]);
    headwind.wind_reverse = true;
    let mut game = flying(&headwind, &[3, 3], &[4, 3])?;
    put(&mut game, CPT, 0, slot(Attitude, 0))?;
    put(&mut game, FO, 0, slot(Attitude, 1))?;
    put(&mut game, CPT, 1, slot(Thrust, 0))?;
    let events = put(&mut game, FO, 1, slot(Thrust, 1))?;
    assert!(has(
        &events,
        &Event::SpeedResolved {
            speed: 3,
            advance: 0
        }
    ));
    Ok(())
}

#[test]
fn reversed_wind_changes_final_round_speed_and_landing() -> Result<(), RuleError> {
    for (reverse, speed, landed) in [(false, 9, false), (true, 3, true)] {
        let mut scenario = with(plain(2, 2), &[ModuleTag::Wind]);
        scenario.wind_reverse = reverse;
        let mut game = landing(&scenario, &[3, 3], &[3, 3])?;
        configured(&mut game);
        game.core.brake_rating = 4;
        put(&mut game, CPT, 0, slot(Attitude, 0))?;
        put(&mut game, FO, 0, slot(Attitude, 1))?;
        put(&mut game, CPT, 1, slot(Thrust, 0))?;
        let events = put(&mut game, FO, 1, slot(Thrust, 1))?;
        assert!(has(&events, &Event::FinalSpeed { speed }));
        assert_eq!(game.phase == Phase::Finished(Outcome::Landed), landed);
        if !landed {
            assert!(matches!(
                &game.phase,
                Phase::Finished(Outcome::RoughLanding(failures))
                    if failures.iter().any(|f| matches!(f, WinFailure::TooFast { speed: 9, .. }))
            ));
        }
    }
    Ok(())
}

#[test]
fn wind_turns_by_current_tilt_even_when_axis_does_not_move() -> Result<(), RuleError> {
    let scenario = with(plain(4, 3), &[ModuleTag::Wind]);
    let mut game = flying(&scenario, &[3], &[3])?;
    game.core.tilt = -2;
    put(&mut game, CPT, 0, slot(Attitude, 0))?;
    let events = put(&mut game, FO, 0, slot(Attitude, 1))?;
    assert!(has(
        &events,
        &Event::DialTurned {
            position: 18,
            modifier: 2
        }
    ));
    Ok(())
}

#[test]
fn wind_orientation_survives_replay_and_turns_in_both_directions()
-> Result<(), Box<dyn std::error::Error>> {
    for reverse in [false, true] {
        let mut scenario = with(plain(4, 3), &[ModuleTag::Wind]);
        scenario.wind_reverse = reverse;
        let (mut engine, _) =
            Engine::<GlidePath>::new(scenario.clone(), 7).map_err(EngineError::Rules)?;
        let wind = engine.view(CPT).modules.wind.ok_or("no wind")?;
        assert_eq!((wind.reverse, wind.position), (reverse, 0));
        assert_eq!(wind.modifier(), if reverse { -3 } else { 3 });
        engine.submit(CPT, Action::Ready, Duration::ZERO)?;
        engine.submit(FO, Action::Ready, Duration::ZERO)?;
        assert_eq!(engine.replay().run()?.view(CPT), engine.view(CPT));

        for (tilt, position, normal_value) in [(-2, 18, 2), (2, 2, 2)] {
            let mut game = flying(&scenario, &[3], &[3])?;
            game.core.tilt = tilt;
            put(&mut game, CPT, 0, slot(Attitude, 0))?;
            let events = put(&mut game, FO, 0, slot(Attitude, 1))?;
            assert!(has(
                &events,
                &Event::DialTurned {
                    position,
                    modifier: if reverse { -normal_value } else { normal_value }
                }
            ));
        }
    }
    Ok(())
}

#[test]
fn icy_rungs_need_both_dice_in_order() -> Result<(), RuleError> {
    let scenario = with(plain(3, 4), &[ModuleTag::IcyRunway]);
    let mut game = flying(&scenario, &[3, 2, 2, 6], &[2, 2, 3, 6])?;
    assert_eq!(
        put(&mut game, CPT, 0, slot(IcyRung, 2)).err(),
        Some(RuleError::OutOfOrder(slot(IcyRung, 2)))
    );
    put(&mut game, CPT, 1, slot(IcyRung, 0))?;
    assert_eq!(game.core.brake_rating, 0);
    let events = put(&mut game, FO, 0, slot(IcyRung, 1))?;
    assert!(has(&events, &Event::RungCompleted { rung: 0 }));
    assert_eq!(game.core.brake_rating, 2);
    game.core.panel.clear();
    assert_eq!(
        put(&mut game, CPT, 2, slot(IcyRung, 0)).err(),
        Some(RuleError::Completed(slot(IcyRung, 0)))
    );
    // The next rung is open now.
    put(&mut game, CPT, 0, slot(IcyRung, 2))?;
    put(&mut game, FO, 2, slot(IcyRung, 3))?;
    assert_eq!(game.core.modules.icy.as_ref().map(|i| i.completed), Some(2));
    assert_eq!(game.core.brake_rating, 3);
    Ok(())
}

#[test]
fn icy_top_is_captain_only_and_bottom_accepts_either_pilot() -> Result<(), RuleError> {
    let scenario = with(plain(3, 4), &[ModuleTag::IcyRunway]);
    let mut game = flying(&scenario, &[2, 2, 1], &[1, 1])?;
    let panel = &game.core.panel;
    assert_eq!(panel.check(CPT, 2, slot(IcyRung, 0)), Ok(()));
    assert_eq!(
        panel.check(FO, 2, slot(IcyRung, 0)),
        Err(RuleError::NotYourSlot(slot(IcyRung, 0)))
    );
    assert_eq!(panel.check(CPT, 2, slot(IcyRung, 1)), Ok(()));
    assert_eq!(panel.check(FO, 2, slot(IcyRung, 1)), Ok(()));
    put(&mut game, CPT, 0, slot(IcyRung, 0))?;
    put(&mut game, FO, 0, slot(Focus, 0))?;
    let events = put(&mut game, CPT, 1, slot(IcyRung, 1))?;
    assert!(has(&events, &Event::RungCompleted { rung: 0 }));
    assert_eq!(game.core.brake_rating, 2);
    Ok(())
}

#[test]
fn an_incomplete_ladder_spoils_the_landing_and_stuck_gear_is_exempt() -> Result<(), RuleError> {
    let scenario = with(plain(2, 3), &[ModuleTag::IcyRunway, ModuleTag::StuckGear]);
    let mut game = flying(&scenario, &[1, 1], &[1, 1])?;
    game.core.route.current = 1;
    game.core.descent.current = game.core.descent.ground();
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
    assert!(failures.contains(&WinFailure::IcyLadderIncomplete));
    assert!(failures.contains(&WinFailure::FlapsNotDeployed));
    assert!(!failures.contains(&WinFailure::GearNotDown));
    assert_eq!(game.core.low, 5);
    Ok(())
}

#[test]
fn engines_out_keep_all_dice_and_drift_forward() -> Result<(), EngineError<RuleError>> {
    let scenario = with(plain(3, 3), &[ModuleTag::EngineOut]);
    let (mut engine, _) = Engine::<GlidePath>::new(scenario, 2).map_err(EngineError::Rules)?;
    engine.submit(CPT, Action::Ready, Duration::ZERO)?;
    engine.submit(FO, Action::Ready, Duration::ZERO)?;
    assert_eq!(engine.status(), Status::Awaiting(vec![CPT]));
    assert_eq!(engine.state().core.hands.get(CPT).len(), 4);
    assert_eq!(engine.state().core.hands.get(FO).len(), 4);
    assert!(matches!(engine.state().phase, Phase::Placement { .. }));

    // Thrust is blocked and not needed; the plane advances by itself at the round's end.
    let scenario = with(plain(3, 3), &[ModuleTag::EngineOut]);
    let mut game = flying(&scenario, &[3, 1, 1, 1], &[3, 1, 1, 1]).map_err(EngineError::Rules)?;
    assert_eq!(
        put(&mut game, CPT, 1, slot(Thrust, 0)).err(),
        Some(RuleError::Blocked(slot(Thrust, 0)))
    );
    for (seat, die, at) in [
        (CPT, 0, slot(Attitude, 0)),
        (FO, 0, slot(Attitude, 1)),
        (CPT, 1, slot(Comms, 0)),
        (FO, 1, slot(Comms, 1)),
        (CPT, 2, slot(Focus, 0)),
        (FO, 2, slot(Focus, 1)),
    ] {
        put(&mut game, seat, die, at).map_err(EngineError::Rules)?;
    }
    assert_eq!(game.core.route.current, 1);
    assert!(matches!(game.phase, Phase::Briefing { .. }));
    Ok(())
}

#[test]
fn engines_out_ends_the_round_after_each_pilot_uses_three_dice() -> Result<(), RuleError> {
    let scenario = with(plain(3, 3), &[ModuleTag::EngineOut]);
    let mut game = flying(&scenario, &[3, 1, 1, 1], &[3, 1, 1, 1])?;
    for (seat, die, at) in [
        (CPT, 0, slot(Attitude, 0)),
        (FO, 0, slot(Attitude, 1)),
        (CPT, 3, slot(Comms, 0)),
        (FO, 1, slot(Comms, 1)),
        (CPT, 1, slot(Focus, 0)),
    ] {
        put(&mut game, seat, die, at)?;
        assert!(matches!(game.phase, Phase::Placement { .. }));
    }
    assert_eq!(game.core.hands.get(CPT).len(), 1);
    assert_eq!(
        game.core.hands.get(CPT).first().map(|die| die.id),
        Some(DieId(2))
    );
    assert_eq!(game.core.placements_left(CPT), 0);
    assert_eq!(
        game.core.check_place(
            CPT,
            crate::state::Placement {
                die: DieId(2),
                slot: slot(Comms, 2),
                focus: 0,
            }
        ),
        Err(RuleError::NotNow)
    );
    put(&mut game, FO, 2, slot(Focus, 1))?;
    assert!(matches!(game.phase, Phase::Briefing { .. }));
    assert_eq!((game.core.route.current, game.core.descent.current), (1, 1));
    Ok(())
}

#[test]
fn engines_out_honors_the_configured_dice_count() -> Result<(), RuleError> {
    let mut scenario = with(plain(3, 3), &[ModuleTag::EngineOut]);
    scenario.tuning.dice_per_seat = 2;
    scenario.tuning.low_visibility_hand = 1;
    let mut game = flying(&scenario, &[3, 1], &[3, 1])?;
    put(&mut game, CPT, 0, slot(Attitude, 0))?;
    assert_eq!(game.core.placements_left(CPT), 0);
    put(&mut game, FO, 0, slot(Attitude, 1))?;
    assert!(matches!(game.phase, Phase::Briefing { .. }));
    assert_eq!(game.core.route.current, 1);
    Ok(())
}

#[test]
fn training_with_engines_out_uses_one_physical_die() -> Result<(), RuleError> {
    let scenario = with(plain(3, 3), &[ModuleTag::EngineOut, ModuleTag::Trainee]);
    let mut game = flying(&scenario, &[4, 3, 1, 1], &[3, 1, 1, 1])?;
    if let Some(trainee) = &mut game.core.modules.trainee {
        trainee.row = vec![1, 2, 3, 4, 5, 6];
    }
    act(
        &mut game,
        CPT,
        Action::Train {
            die: DieId(0),
            token_slot: slot(Attitude, 0),
        },
    )?;
    assert_eq!(game.core.placements_left(CPT), 2);
    assert_eq!(game.core.hands.get(CPT).len(), 3);
    assert!(
        game.core
            .panel
            .slot(slot(Attitude, 0))
            .is_some_and(|s| s.occupant.is_some_and(|p| p.trainee_token))
    );
    Ok(())
}

#[test]
fn engines_out_with_low_visibility_draws_replacements_until_three_are_used() -> Result<(), RuleError>
{
    for turbulent in [false, true] {
        let mut scenario = with(plain(3, 3), &[ModuleTag::EngineOut]);
        if let Some(step) = scenario.descent.steps.first_mut() {
            step.weather.push(Weather::LowVisibility);
            if turbulent {
                step.weather.push(Weather::Turbulence);
            }
        }
        let mut game = flying(&scenario, &[3, 1], &[3, 1])?;
        for seat in [CPT, FO] {
            *game.core.reserve.get_mut(seat) = 2;
        }
        for (seat, die, at, draws) in [
            (CPT, 0, slot(Attitude, 0), true),
            (FO, 0, slot(Attitude, 1), true),
            (CPT, 1, slot(Comms, 0), true),
            (FO, 1, slot(Comms, 1), true),
            (CPT, 2, slot(Focus, 0), false),
            (FO, 2, slot(Focus, 1), false),
        ] {
            game.core.die_mut(seat, DieId(die))?.value = if at.station == Attitude { 3 } else { 1 };
            let events = put(&mut game, seat, die, at)?;
            assert_eq!(has(&events, &Event::ReserveDrawn { seat }), draws);
            if seat == CPT && die == 2 {
                assert_eq!(
                    (game.core.hands.get(CPT).len(), *game.core.reserve.get(CPT)),
                    (1, 0)
                );
                assert!(!game.core.can_place(CPT));
            }
        }
        assert!(matches!(game.phase, Phase::Briefing { .. }));
        assert_eq!((game.core.route.current, game.core.descent.current), (1, 1));
    }
    Ok(())
}

#[test]
fn engines_out_last_usable_die_into_radio_silence_cannot_be_undone() -> Result<(), RuleError> {
    let mut route = vec![segment(0), segment(0), segment(0)];
    if let Some(second) = route.get_mut(1) {
        second.events.push(RouteEvent::RadioSilence);
    }
    let scenario = with(
        scenario(route, 3),
        &[ModuleTag::EngineOut, ModuleTag::RadioSilence],
    );
    let mut game = flying(&scenario, &[3, 1, 1, 1], &[3, 1, 1, 1])?;
    for (seat, die, at) in [
        (CPT, 0, slot(Attitude, 0)),
        (FO, 0, slot(Attitude, 1)),
        (CPT, 1, slot(Comms, 0)),
        (FO, 1, slot(Comms, 1)),
        (CPT, 2, slot(Focus, 0)),
    ] {
        put(&mut game, seat, die, at)?;
    }
    let last = Action::PlaceDie {
        die: DieId(2),
        slot: slot(Focus, 1),
        focus: 0,
    };
    assert_eq!(game.reversal(FO, &last), tabletop_core::Reversal::Never);
    let events = act(&mut game, FO, last)?;
    assert!(
        events
            .iter()
            .any(|e| matches!(e.event, Event::BriefingSkipped { .. }))
    );
    assert!(matches!(game.phase, Phase::Placement { .. }));
    assert_eq!(
        (
            game.core.hands.get(CPT).len(),
            game.core.hands.get(FO).len()
        ),
        (4, 4)
    );
    Ok(())
}

#[test]
fn stuck_gear_restricts_faults_to_those_clearable_by_the_captain() -> Result<(), RuleError> {
    let mut scenario = with(plain_with_fault(3, 3), &[ModuleTag::SystemFaults]);
    let core = Core::new(&scenario)?;
    assert_eq!(
        core.modules.faults.as_ref().map(|f| f.hidden.as_slice()),
        Some(FaultId::ALL.as_slice())
    );
    scenario.modules.push(ModuleTag::StuckGear);
    let core = Core::new(&scenario)?;
    assert_eq!(
        core.modules.faults.as_ref().map(|f| f.hidden.as_slice()),
        Some([FaultId::F1, FaultId::F4, FaultId::F6].as_slice())
    );
    let without_faults = with(plain(3, 3), &[ModuleTag::StuckGear]);
    assert!(Core::new(&without_faults)?.modules.faults.is_none());
    Ok(())
}

#[test]
fn stuck_gear_reveals_only_blue_faults_and_replays() -> Result<(), Box<dyn std::error::Error>> {
    let mut scenario =
        crate::data::Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))?
            .scenario("S12")?;
    if let Some(first) = scenario.route.segments.first_mut() {
        first.events.push(RouteEvent::Fault);
    }
    for seed in 0..12 {
        let (mut engine, _) =
            Engine::<GlidePath>::new(scenario.clone(), seed).map_err(EngineError::Rules)?;
        engine.submit(CPT, Action::Ready, Duration::ZERO)?;
        let events = engine.submit(FO, Action::Ready, Duration::ZERO)?;
        let revealed = events
            .iter()
            .find_map(|e| match e.event {
                Event::FaultRevealed { fault } => Some(fault),
                _ => None,
            })
            .ok_or("no fault revealed")?;
        assert!([FaultId::F1, FaultId::F4, FaultId::F6].contains(&revealed));
        assert_eq!(engine.replay().run()?.view(CPT), engine.view(CPT));
    }
    Ok(())
}

#[test]
fn multiple_fault_events_reveal_multiple_tokens_and_replay()
-> Result<(), Box<dyn std::error::Error>> {
    let mut scenario = with(plain_with_fault(3, 3), &[ModuleTag::SystemFaults]);
    scenario
        .route
        .segments
        .first_mut()
        .ok_or("missing starting segment")?
        .events
        .extend([RouteEvent::Fault, RouteEvent::Fault]);
    let (mut engine, _) = Engine::<GlidePath>::new(scenario, 7).map_err(EngineError::Rules)?;
    engine.submit(CPT, Action::Ready, Duration::ZERO)?;
    let events = engine.submit(FO, Action::Ready, Duration::ZERO)?;
    let revealed: Vec<_> = events
        .iter()
        .filter_map(|event| match event.event {
            Event::FaultRevealed { fault } => Some(fault),
            _ => None,
        })
        .collect();
    assert_eq!(revealed.len(), 2);
    assert_ne!(revealed.first(), revealed.last());
    assert_eq!(engine.replay().run()?.view(CPT), engine.view(CPT));
    Ok(())
}

#[test]
fn engines_out_land_with_no_speed() -> Result<(), RuleError> {
    let scenario = with(plain(2, 2), &[ModuleTag::EngineOut]);
    let mut game = flying(&scenario, &[3, 1, 1], &[3, 1, 1])?;
    game.core.route.current = 1;
    game.core.descent.current = 1;
    for (seat, die, at) in [
        (CPT, 0, slot(Attitude, 0)),
        (FO, 0, slot(Attitude, 1)),
        (CPT, 1, slot(Comms, 0)),
        (FO, 1, slot(Comms, 1)),
    ] {
        put(&mut game, seat, die, at)?;
    }
    let Phase::Finished(Outcome::RoughLanding(failures)) = &game.phase else {
        return Err(RuleError::Internal("expected a rough landing"));
    };
    // Speed 0 never beats the brakes, and the plane did not overshoot.
    assert!(
        !failures
            .iter()
            .any(|f| matches!(f, WinFailure::TooFast { .. }))
    );
    assert_eq!(game.core.route.current, 1);
    Ok(())
}

#[test]
fn engines_out_can_land_after_advancing_both_tracks() -> Result<(), RuleError> {
    let scenario = with(plain(2, 2), &[ModuleTag::EngineOut]);
    let mut game = flying(&scenario, &[3, 1, 3, 6], &[3, 1, 2, 6])?;
    for (seat, die, at) in [
        (CPT, 0, slot(Attitude, 0)),
        (FO, 0, slot(Attitude, 1)),
        (CPT, 1, slot(Gear, 0)),
        (FO, 1, slot(Flaps, 0)),
        (CPT, 2, slot(Gear, 1)),
        (FO, 2, slot(Flaps, 1)),
    ] {
        put(&mut game, seat, die, at)?;
    }
    assert_eq!((game.core.route.current, game.core.descent.current), (1, 1));
    assert!(matches!(game.phase, Phase::Briefing { .. }));
    act(&mut game, CPT, Action::Ready)?;
    act(&mut game, FO, Action::Ready)?;
    hand(&mut game.core, CPT, &[3, 5, 1, 6]);
    hand(&mut game.core, FO, &[3, 3, 5, 6]);
    for (seat, die, at) in [
        (CPT, 0, slot(Attitude, 0)),
        (FO, 0, slot(Attitude, 1)),
        (CPT, 1, slot(Gear, 2)),
        (FO, 1, slot(Flaps, 2)),
        (CPT, 2, slot(Focus, 0)),
        (FO, 2, slot(Flaps, 3)),
    ] {
        put(&mut game, seat, die, at)?;
    }
    assert_eq!(game.phase, Phase::Finished(Outcome::Landed));
    assert_eq!(game.core.route.current, 1);
    assert_eq!(game.core.final_speed, Some(0));
    Ok(())
}

#[test]
fn stuck_gear_can_land_without_deploying_gear() -> Result<(), RuleError> {
    let scenario = with(plain(2, 2), &[ModuleTag::StuckGear]);
    let mut game = landing(&scenario, &[1, 1], &[1, 1])?;
    for target in &mut game.core.panel.slots {
        if target.id.station == Flaps || target.id == slot(crate::types::StationKind::Brakes, 0) {
            target.deployed = true;
        }
    }
    game.core.brake_rating = 2;
    assert!(
        game.core
            .panel
            .station(Gear)
            .all(|s| s.blocked && !s.deployed)
    );
    controls(&mut game)?;
    assert_eq!(game.phase, Phase::Finished(Outcome::Landed));
    Ok(())
}

#[test]
fn the_timer_ends_placement() -> Result<(), RuleError> {
    let scenario = with(plain(3, 3), &[ModuleTag::Timer]);
    // The Captain still holds a die when time runs out.
    let mut game = flying(&scenario, &[3, 3, 1], &[3, 3])?;
    game.core.placement_started = Duration::from_secs(5);
    assert_eq!(game.deadline(), Some(Duration::from_secs(65)));
    put(&mut game, CPT, 0, slot(Attitude, 0))?;
    put(&mut game, FO, 0, slot(Attitude, 1))?;
    put(&mut game, CPT, 1, slot(Thrust, 0))?;
    put(&mut game, FO, 1, slot(Thrust, 1))?;
    // All controls are filled, so time running out just ends the round.
    let mut clock = rng();
    let events = game.on_timeout(&mut Ctx {
        rng: &mut clock,
        now: Duration::from_secs(65),
    });
    assert!(has(&events, &Event::TimeUp));
    assert!(matches!(game.phase, Phase::Briefing { .. }));
    assert_eq!(game.deadline(), None);

    let mut late = flying(&scenario, &[3, 3], &[3, 3])?;
    put(&mut late, CPT, 0, slot(Attitude, 0))?;
    let mut clock = rng();
    late.on_timeout(&mut Ctx {
        rng: &mut clock,
        now: Duration::from_secs(60),
    });
    assert_eq!(
        late.phase,
        Phase::Finished(Outcome::Lost(LossReason::ControlsNeglected))
    );
    Ok(())
}

#[test]
fn faults_disable_a_station_until_cleared() -> Result<(), RuleError> {
    let mut faulty: Vec<Segment> = vec![segment(0), segment(0), segment(0)];
    if let Some(first) = faulty.first_mut() {
        first.events.push(RouteEvent::Fault);
    }
    let scenario = with(scenario(faulty, 3), &[ModuleTag::SystemFaults]);
    let (mut engine, _) = Engine::<GlidePath>::new(scenario.clone(), 1)
        .map_err(|_| RuleError::Internal("no game"))?;
    let _ = engine.submit(CPT, Action::Ready, Duration::ZERO);
    let events = engine
        .submit(FO, Action::Ready, Duration::ZERO)
        .map_err(|_| RuleError::Internal("not ready"))?;
    let revealed = events
        .iter()
        .find_map(|e| match e.event {
            Event::FaultRevealed { fault } => Some(fault),
            _ => None,
        })
        .ok_or(RuleError::Internal("no fault revealed"))?;
    assert!(engine.state().core.panel.slot(revealed.slot()).is_some());

    let mut game = flying(&scenario, &[1, 3], &[3, 2])?;
    activate(&mut game, FaultId::F3);
    assert_eq!(
        put(&mut game, CPT, 0, slot(Gear, 0)).err(),
        Some(RuleError::Blocked(slot(Gear, 0)))
    );
    assert_eq!(game.core.low, 5);
    put(&mut game, CPT, 0, slot(Comms, 0))?;
    // An FO 3 clears F3; the die stays on the token for the round.
    let events = put(&mut game, FO, 0, FaultId::F3.slot())?;
    assert!(has(&events, &Event::FaultCleared { fault: FaultId::F3 }));
    put(&mut game, CPT, 1, slot(Gear, 1))?;
    assert_eq!(game.core.low, 6);
    game.core.panel.clear();
    assert!(game.core.panel.slot(FaultId::F3.slot()).is_none());
    Ok(())
}

#[test]
fn disabled_spaces_reject_traffic_dice_and_trainee_tokens() -> Result<(), RuleError> {
    let scenario = with(
        plain_with_fault(3, 5),
        &[ModuleTag::SystemFaults, ModuleTag::Trainee],
    );
    let mut game = flying(&scenario, &[2], &[2])?;
    activate(&mut game, FaultId::F3);
    game.core
        .modules
        .trainee
        .as_mut()
        .ok_or(RuleError::Internal("missing trainee"))?
        .row = vec![1];
    let target = slot(Gear, 0);
    assert_eq!(
        act(
            &mut game,
            CPT,
            Action::Train {
                die: DieId(0),
                token_slot: target
            }
        )
        .err(),
        Some(RuleError::Blocked(target))
    );
    game.phase = Phase::Window {
        window: Window::Synchronisation { by: CPT, value: 1 },
        waiting: vec![FO],
    };
    assert_eq!(
        act(
            &mut game,
            FO,
            Action::PlaceTraffic {
                slot: target,
                focus: 0
            }
        )
        .err(),
        Some(RuleError::Blocked(target))
    );
    Ok(())
}

#[test]
fn turbulence_rerolls_and_low_visibility_draws_from_the_reserve()
-> Result<(), EngineError<RuleError>> {
    let mut stormy = plain(3, 3);
    if let Some(step) = stormy.descent.steps.first_mut() {
        step.weather = vec![Weather::LowVisibility];
    }
    let (mut engine, _) = Engine::<GlidePath>::new(stormy, 3).map_err(EngineError::Rules)?;
    engine.submit(CPT, Action::Ready, Duration::ZERO)?;
    engine.submit(FO, Action::Ready, Duration::ZERO)?;
    let view = engine.view(CPT);
    assert_eq!((view.hand.len(), view.reserve), (2, 2));
    let die = view.hand.first().map_or(DieId(0), |d| d.id);
    engine.submit(
        CPT,
        Action::PlaceDie {
            die,
            slot: slot(Comms, 0),
            focus: 0,
        },
        Duration::ZERO,
    )?;
    let view = engine.view(CPT);
    assert_eq!((view.hand.len(), view.reserve), (2, 1));
    assert_eq!(engine.view(FO).partner_reserve, 1);

    let mut bumpy = plain(3, 3);
    if let Some(step) = bumpy.descent.steps.first_mut() {
        step.weather = vec![Weather::Turbulence];
    }
    let mut game = flying(&bumpy, &[3, 3, 3], &[3]).map_err(EngineError::Rules)?;
    let events = put(&mut game, CPT, 0, slot(Comms, 0)).map_err(EngineError::Rules)?;
    assert!(events.iter().any(|e| matches!(
        &e.event,
        Event::Rerolled { seat: CPT, dice } if dice.len() == 2
    )));
    assert!(events.iter().any(|e| e.event
        == Event::RerollCount {
            seat: CPT,
            count: 2
        }));
    Ok(())
}

#[test]
fn late_clearance_starts_lower_and_radio_silence_skips_the_briefing() -> Result<(), RuleError> {
    let late = with(plain(3, 4), &[ModuleTag::LateClearance]);
    let core = Core::new(&late)?;
    assert_eq!((core.descent.current, core.round), (1, 2));

    let mut quiet: Vec<Segment> = vec![segment(0), segment(0), segment(0)];
    if let Some(first) = quiet.first_mut() {
        first.events.push(RouteEvent::RadioSilence);
    }
    let mut game = flying(
        &with(scenario(quiet, 3), &[ModuleTag::RadioSilence]),
        &[3, 2, 1],
        &[3, 1],
    )?;
    for (seat, die, at) in [
        (CPT, 0, slot(Attitude, 0)),
        (FO, 0, slot(Attitude, 1)),
        (CPT, 1, slot(Thrust, 0)),
        (FO, 1, slot(Thrust, 1)),
    ] {
        put(&mut game, seat, die, at)?;
    }
    // The round's last die starts the next round (new dice), so it cannot be taken back.
    let last = Action::PlaceDie {
        die: DieId(2),
        slot: slot(Gear, 0),
        focus: 0,
    };
    assert_eq!(game.reversal(CPT, &last), tabletop_core::Reversal::Never);
    let events = act(&mut game, CPT, last)?;
    // Speed 3: the plane stays on the silent segment, so the next round starts at once.
    assert!(
        events
            .iter()
            .any(|e| matches!(e.event, Event::BriefingSkipped { round: 2, .. }))
    );
    assert!(matches!(game.phase, Phase::Placement { .. }));
    assert_eq!(game.core.hands.get(CPT).len(), 4);
    Ok(())
}

#[test]
fn late_clearance_skips_only_the_first_space_and_uses_the_new_space_effects()
-> Result<(), EngineError<RuleError>> {
    for (first_retry, second_retry) in [(true, false), (false, true)] {
        let mut scenario = with(plain(3, 4), &[ModuleTag::LateClearance]);
        let [first, second, ..] = scenario.descent.steps.as_mut_slice() else {
            return Err(EngineError::Rules(RuleError::Internal("missing steps")));
        };
        first.altitude = 9000;
        first.retry = first_retry;
        second.altitude = 7500;
        second.retry = second_retry;
        second.first = FO;
        second.weather = vec![Weather::LowVisibility];
        let mut ordinary = scenario.clone();
        ordinary.modules.clear();
        let ordinary_start = Core::new(&ordinary).map_err(EngineError::Rules)?;
        let shortened_start = Core::new(&scenario).map_err(EngineError::Rules)?;
        assert_eq!(
            ordinary_start.descent.ground() - ordinary_start.descent.current,
            shortened_start.descent.ground() - shortened_start.descent.current + 1
        );
        let (mut engine, _) = Engine::<GlidePath>::new(scenario, 7).map_err(EngineError::Rules)?;
        assert_eq!(engine.view(CPT).descent.current, 1);
        assert_eq!(
            engine.view(CPT).descent.step().map(|s| s.altitude),
            Some(7500)
        );
        engine.submit(CPT, Action::Ready, Duration::ZERO)?;
        let events = engine.submit(FO, Action::Ready, Duration::ZERO)?;
        let view = engine.view(FO);
        assert_eq!(view.retry, u8::from(second_retry));
        assert_eq!(has(&events, &Event::RetryCollected), second_retry);
        assert_eq!((view.hand.len(), view.reserve), (2, 2));
        assert!(matches!(
            engine.state().phase,
            Phase::Placement { active: FO, .. }
        ));
        assert_eq!(view.descent.ground() - view.descent.current, 2);
    }
    Ok(())
}

#[test]
fn late_clearance_starts_at_the_configured_space_and_skips_earlier_effects()
-> Result<(), Box<dyn std::error::Error>> {
    for offset in 1..=3 {
        let mut scenario = with(plain(3, 5), &[ModuleTag::LateClearance]);
        scenario.late_clearance_offset = offset;
        for (index, step) in scenario.descent.steps.iter_mut().enumerate() {
            step.retry = index == offset || index < offset.min(2);
            if index == offset {
                step.altitude = 3500;
                step.first = FO;
                step.weather = vec![Weather::LowVisibility];
            }
        }
        let encoded = ron::to_string(&scenario)?;
        let scenario: Scenario = ron::from_str(&encoded)?;
        let (mut engine, _) = Engine::<GlidePath>::new(scenario, 7).map_err(EngineError::Rules)?;
        assert_eq!(engine.view(CPT).descent.current, offset);
        assert_eq!(
            engine.view(CPT).round,
            u16::try_from(offset + 1).unwrap_or_default()
        );
        engine.submit(CPT, Action::Ready, Duration::ZERO)?;
        let events = engine.submit(FO, Action::Ready, Duration::ZERO)?;
        let view = engine.view(FO);
        assert_eq!(view.descent.step().map(|s| s.altitude), Some(3500));
        assert_eq!(view.retry, 1);
        assert_eq!(
            events
                .iter()
                .filter(|e| e.event == Event::RetryCollected)
                .count(),
            1
        );
        assert_eq!((view.hand.len(), view.reserve), (2, 2));
        assert!(matches!(
            engine.state().phase,
            Phase::Placement { active: FO, .. }
        ));
        assert_eq!(view.descent.steps.len() - view.descent.current, 5 - offset);
        let replayed = engine.replay().run()?;
        assert_eq!(replayed.view(FO), view);
    }
    Ok(())
}

#[test]
fn disabled_rungs_cannot_be_used_until_the_fault_is_cleared() -> Result<(), RuleError> {
    let scenario = with(
        plain_with_fault(3, 4),
        &[ModuleTag::IcyRunway, ModuleTag::SystemFaults],
    );
    let mut game = flying(&scenario, &[2, 2], &[2, 2])?;
    activate(&mut game, FaultId::F2);
    assert_eq!(
        put(&mut game, CPT, 0, slot(IcyRung, 0)).err(),
        Some(RuleError::Blocked(slot(IcyRung, 0)))
    );
    assert!(game.view(CPT).value_fits(2, slot(IcyRung, 0)).is_err());
    put(&mut game, CPT, 0, slot(Comms, 0))?;
    let events = put(&mut game, FO, 1, FaultId::F2.slot())?;
    assert!(has(&events, &Event::FaultCleared { fault: FaultId::F2 }));
    put(&mut game, CPT, 1, slot(IcyRung, 0))?;
    let events = put(&mut game, FO, 0, slot(IcyRung, 1))?;
    assert!(
        events
            .iter()
            .any(|e| matches!(e.event, Event::RungCompleted { .. }))
    );
    assert_eq!(game.core.modules.icy.as_ref().map(|i| i.completed), Some(1));
    assert_eq!(game.core.brake_rating, 2);
    Ok(())
}

#[test]
fn fault_clearing_dice_match_the_printed_tokens() -> Result<(), RuleError> {
    let scenario = with(plain_with_fault(3, 3), &[ModuleTag::SystemFaults]);
    for (fault, seats, value) in [
        (FaultId::F1, SeatRule::Either, 1),
        (FaultId::F2, SeatRule::Only(FO), 2),
        (FaultId::F3, SeatRule::Only(FO), 3),
        (FaultId::F4, SeatRule::Only(CPT), 4),
        (FaultId::F5, SeatRule::Only(FO), 5),
        (FaultId::F6, SeatRule::Only(CPT), 6),
    ] {
        for seat in [CPT, FO] {
            let mut game = flying(&scenario, &[value, 1], &[value, 1])?;
            activate(&mut game, fault);
            assert_eq!(
                game.core.panel.check(seat, value, fault.slot()).is_ok(),
                seats.allows(seat)
            );
            assert!(
                game.core
                    .panel
                    .check(seat, value % 6 + 1, fault.slot())
                    .is_err()
            );
            if seats.allows(seat) {
                game.phase = Phase::Placement {
                    active: seat,
                    retried: false,
                };
                let events = put(&mut game, seat, 0, fault.slot())?;
                assert!(has(&events, &Event::FaultCleared { fault }));
            }
        }
    }
    Ok(())
}

#[test]
fn a_pilot_whose_dice_fit_nowhere_is_skipped() -> Result<(), RuleError> {
    // Stuck Gear: once Attitude, Thrust, Comms and Focus are taken, a Captain's 3 fits nowhere
    // (the brakes start at 2).
    let scenario = with(plain(3, 3), &[ModuleTag::StuckGear]);
    let mut game = flying(&scenario, &[3], &[4, 4])?;
    game.phase = Phase::Placement {
        active: FO,
        retried: false,
    };
    for at in [
        slot(Attitude, 0),
        slot(Thrust, 0),
        slot(Comms, 0),
        slot(Focus, 0),
        slot(Focus, 1),
        slot(Focus, 2),
    ] {
        if let Some(target) = game.core.panel.slot_mut(at) {
            target.occupant = Some(Placed::new(CPT, 4));
        }
    }
    put(&mut game, FO, 0, slot(Attitude, 1))?;
    // The Captain can't place, so the First Officer goes again.
    assert!(matches!(game.phase, Phase::Placement { active: FO, .. }));
    let events = put(&mut game, FO, 1, slot(Thrust, 1))?;
    // Nobody can place: the Captain's die is ignored and the round ends normally.
    assert!(has(&events, &Event::NoPlacement));
    assert!(matches!(game.phase, Phase::Briefing { .. }));
    assert_eq!(game.core.route.current, 1);
    Ok(())
}

#[test]
fn a_last_die_flying_into_radio_silence_cannot_be_taken_back() -> Result<(), RuleError> {
    let mut quiet: Vec<Segment> = vec![segment(0), segment(0), segment(0)];
    if let Some(second) = quiet.get_mut(1) {
        second.events.push(RouteEvent::RadioSilence);
    }
    let mut game = flying(
        &with(scenario(quiet, 3), &[ModuleTag::RadioSilence]),
        &[3, 4],
        &[3, 4],
    )?;
    for (seat, die, at) in [
        (CPT, 0, slot(Attitude, 0)),
        (FO, 0, slot(Attitude, 1)),
        (CPT, 1, slot(Thrust, 0)),
    ] {
        put(&mut game, seat, die, at)?;
    }
    // Speed 8 moves the plane onto the silent segment, so the next round rolls at once.
    let last = Action::PlaceDie {
        die: DieId(1),
        slot: slot(Thrust, 1),
        focus: 0,
    };
    assert_eq!(game.reversal(FO, &last), tabletop_core::Reversal::Never);
    let events = act(&mut game, FO, last)?;
    assert_eq!(game.core.route.current, 1);
    assert!(
        events
            .iter()
            .any(|e| matches!(e.event, Event::BriefingSkipped { .. }))
    );
    Ok(())
}

#[test]
fn passing_through_radio_silence_does_not_skip_the_briefing() -> Result<(), RuleError> {
    let mut quiet = vec![segment(0), segment(0), segment(0), segment(0)];
    if let Some(second) = quiet.get_mut(1) {
        second.events.push(RouteEvent::RadioSilence);
    }
    let mut game = flying(
        &with(scenario(quiet, 4), &[ModuleTag::RadioSilence]),
        &[3, 6],
        &[3, 6],
    )?;
    controls(&mut game)?;
    assert_eq!(game.core.route.current, 2);
    assert!(matches!(game.phase, Phase::Briefing { .. }));
    Ok(())
}

#[test]
fn the_view_says_where_a_particular_die_may_go() -> Result<(), RuleError> {
    let scenario = with(plain(3, 3), &[ModuleTag::Trainee]);
    let mut game = flying(&scenario, &[4, 4], &[3])?;
    if let Some(trainee) = &mut game.core.modules.trainee {
        trainee.row = vec![1, 2, 3, 4, 5, 6];
    }
    game.core.focus = 1;
    let view = game.view(CPT);
    // Both 4s may go anywhere a 4 fits, and only on the Captain's own Training slot.
    for die in [DieId(0), DieId(1)] {
        let targets = view.targets(die);
        assert!(targets.contains(&slot(Attitude, 0)));
        assert!(targets.contains(&Trainee::slot(CPT)));
        assert!(!targets.contains(&Trainee::slot(FO)));
        assert!(!targets.contains(&slot(Attitude, 1)));
        assert_ne!(view.placements_for(die), Vec::new());
    }
    // Gear 1 takes 1-2: a 4 can't get there with one Focus token; Gear 2 (3-4) takes it as is,
    // and Focus would change nothing.
    assert_eq!(
        view.focus_choices(DieId(1), slot(Gear, 0)),
        Vec::<i8>::new()
    );
    assert_eq!(view.focus_choices(DieId(1), slot(Gear, 1)), vec![0]);
    // Every placement of die #1 names die #1, though legal_actions only names die #0.
    assert!(view.placements_for(DieId(1)).iter().all(|a| matches!(
        a,
        Action::PlaceDie { die: DieId(1), .. } | Action::Train { die: DieId(1), .. }
    )));
    // Not this pilot's turn: nowhere.
    let partner = game.view(FO);
    assert_eq!(partner.targets(DieId(0)), Vec::new());
    assert_eq!(partner.placements_for(DieId(0)), Vec::new());
    Ok(())
}

#[test]
fn fuel_runs_out_on_the_last_round_and_on_its_own_slot() -> Result<(), RuleError> {
    // Final round: the end-of-round penalty comes before the landing.
    let tank = with(plain(2, 2), &[ModuleTag::Fuel]);
    let mut exact = landing(&tank, &[1, 1], &[1, 1])?;
    set_fuel(&mut exact, 6);
    controls(&mut exact)?;
    assert_eq!(fuel(&exact), 0);
    assert!(matches!(
        exact.phase,
        Phase::Finished(Outcome::RoughLanding(_))
    ));

    let mut game = landing(&tank, &[1, 1], &[1, 1])?;
    set_fuel(&mut game, 5);
    controls(&mut game)?;
    assert_eq!(
        game.phase,
        Phase::Finished(Outcome::Lost(LossReason::OutOfFuel))
    );

    // Reaching 0 is safe; a further burn moves the marker to X.
    let mut game = flying(&with(plain(3, 3), &[ModuleTag::Fuel]), &[3], &[1])?;
    set_fuel(&mut game, 3);
    put(&mut game, CPT, 0, slot(Fuel, 0))?;
    assert_eq!(fuel(&game), 0);
    assert!(matches!(game.phase, Phase::Placement { .. }));
    let mut empty = flying(&with(plain(3, 3), &[ModuleTag::Fuel]), &[1], &[1])?;
    set_fuel(&mut empty, 0);
    put(&mut empty, CPT, 0, slot(Fuel, 0))?;
    assert_eq!(fuel(&empty), -1);
    assert_eq!(
        empty.phase,
        Phase::Finished(Outcome::Lost(LossReason::OutOfFuel))
    );

    // A leak burns on the final round's Thrust too.
    let leak = with(plain(2, 2), &[ModuleTag::FuelLeak]);
    let mut exact = landing(&leak, &[1, 1], &[1, 3])?;
    set_fuel(&mut exact, 3);
    controls(&mut exact)?;
    assert_eq!(fuel(&exact), 0);
    assert!(matches!(
        exact.phase,
        Phase::Finished(Outcome::RoughLanding(_))
    ));
    let mut empty = landing(&leak, &[1, 1], &[1, 3])?;
    set_fuel(&mut empty, 2);
    controls(&mut empty)?;
    assert_eq!(fuel(&empty), -1);
    assert_eq!(
        empty.phase,
        Phase::Finished(Outcome::Lost(LossReason::OutOfFuel))
    );
    let mut game = landing(&leak, &[1, 1], &[1, 3])?;
    controls(&mut game)?;
    assert_eq!((fuel(&game), game.core.final_speed), (17, Some(4)));
    assert!(matches!(
        game.phase,
        Phase::Finished(Outcome::RoughLanding(_))
    ));
    Ok(())
}

#[test]
fn the_whole_ladder_in_one_round_requires_speed_below_six() -> Result<(), RuleError> {
    let mut icy = with(plain(2, 2), &[ModuleTag::IcyRunway]);
    icy.tuning.dice_per_seat = 6;
    let mut game = landing(&icy, &[2, 3, 4, 5, 3, 3], &[2, 3, 4, 5, 3, 3])?;
    configured(&mut game);
    for rung in 0..4 {
        put(&mut game, CPT, rung, slot(IcyRung, 2 * rung))?;
        let events = put(&mut game, FO, rung, slot(IcyRung, 2 * rung + 1))?;
        assert!(has(
            &events,
            &Event::RungCompleted {
                rung: usize::from(rung)
            }
        ));
    }
    assert_eq!(game.core.brake_rating, 6);
    for (seat, die, at) in [
        (CPT, 4, slot(Attitude, 0)),
        (FO, 4, slot(Attitude, 1)),
        (CPT, 5, slot(Thrust, 0)),
        (FO, 5, slot(Thrust, 1)),
    ] {
        put(&mut game, seat, die, at)?;
    }
    // Speed 6 is not below the marker past 5.
    assert!(matches!(
        &game.phase,
        Phase::Finished(Outcome::RoughLanding(failures))
            if failures.contains(&WinFailure::TooFast { speed: 6, brakes: 6 })
    ));
    let mut slower = landing(&icy, &[2, 3, 4, 5, 3, 2], &[2, 3, 4, 5, 3, 3])?;
    configured(&mut slower);
    for rung in 0..4 {
        put(&mut slower, CPT, rung, slot(IcyRung, 2 * rung))?;
        put(&mut slower, FO, rung, slot(IcyRung, 2 * rung + 1))?;
    }
    for (seat, die, at) in [
        (CPT, 4, slot(Attitude, 0)),
        (FO, 4, slot(Attitude, 1)),
        (CPT, 5, slot(Thrust, 0)),
        (FO, 5, slot(Thrust, 1)),
    ] {
        put(&mut slower, seat, die, at)?;
    }
    assert_eq!(slower.phase, Phase::Finished(Outcome::Landed));
    Ok(())
}

#[test]
fn the_timer_runs_from_the_roll_until_the_round_ends() -> Result<(), RuleError> {
    let timed = with(plain(3, 3), &[ModuleTag::Timer]);
    let mut game = flying(&timed, &[3, 3, 1], &[3, 3])?;
    let minute = Some(Duration::from_secs(60));
    for (phase, deadline) in [
        (
            Phase::Reroll {
                next: CPT,
                done: Vec::new(),
            },
            minute,
        ),
        (
            Phase::Window {
                window: Window::Synchronisation { by: CPT, value: 3 },
                waiting: vec![FO],
            },
            minute,
        ),
        (
            Phase::Window {
                window: Window::WorkingTogether {
                    by: CPT,
                    die: DieId(0),
                    value: 3,
                    resume: crate::game::Resume::Placement {
                        active: CPT,
                        retried: false,
                    },
                },
                waiting: vec![FO],
            },
            minute,
        ),
        (
            Phase::Stalled {
                order: [CPT, FO],
                retried: false,
                passed: Vec::new(),
            },
            minute,
        ),
        (Phase::Briefing { ready: Vec::new() }, None),
    ] {
        game.phase = phase.clone();
        assert_eq!(game.deadline(), deadline, "{phase:?}");
    }

    // Time running out during a reroll ends the round like any other time.
    let mut game = flying(&timed, &[3, 3, 1], &[3, 3])?;
    controls(&mut game)?;
    game.phase = Phase::Reroll {
        next: CPT,
        done: vec![FO],
    };
    let mut clock = rng();
    let events = game.on_timeout(&mut Ctx {
        rng: &mut clock,
        now: Duration::from_secs(60),
    });
    assert!(has(&events, &Event::TimeUp));
    assert!(matches!(game.phase, Phase::Briefing { .. }));
    Ok(())
}

#[test]
fn timer_starts_at_the_roll_with_engines_out() -> Result<(), EngineError<RuleError>> {
    let scenario = with(plain(3, 3), &[ModuleTag::Timer, ModuleTag::EngineOut]);
    let (mut engine, _) = Engine::<GlidePath>::new(scenario, 4).map_err(EngineError::Rules)?;
    engine.submit(CPT, Action::Ready, Duration::from_secs(99))?;
    assert_eq!(engine.state().deadline(), None);
    engine.submit(FO, Action::Ready, Duration::from_secs(100))?;
    assert_eq!(engine.state().deadline(), Some(Duration::from_secs(160)));
    assert!(matches!(engine.state().phase, Phase::Placement { .. }));
    assert_eq!(engine.state().deadline(), Some(Duration::from_secs(160)));
    Ok(())
}

#[test]
fn low_visibility_with_engines_out_or_turbulence() -> Result<(), EngineError<RuleError>> {
    let mut foggy = with(plain(3, 3), &[ModuleTag::EngineOut]);
    if let Some(step) = foggy.descent.steps.first_mut() {
        step.weather = vec![Weather::LowVisibility];
    }
    let (mut engine, _) = Engine::<GlidePath>::new(foggy, 4).map_err(EngineError::Rules)?;
    engine.submit(CPT, Action::Ready, Duration::ZERO)?;
    engine.submit(FO, Action::Ready, Duration::ZERO)?;
    assert!(matches!(engine.state().phase, Phase::Placement { .. }));
    let view = engine.view(CPT);
    assert_eq!((view.hand.len(), view.reserve), (2, 2));

    let mut rough = plain(3, 3);
    if let Some(step) = rough.descent.steps.first_mut() {
        step.weather = vec![Weather::Turbulence, Weather::LowVisibility];
    }
    let mut game = flying(&rough, &[3, 3], &[3]).map_err(EngineError::Rules)?;
    *game.core.reserve.get_mut(CPT) = 2;
    let events = put(&mut game, CPT, 0, slot(Comms, 0)).map_err(EngineError::Rules)?;
    assert!(has(&events, &Event::ReserveDrawn { seat: CPT }));
    // The die left in hand is rerolled, and the reserve die comes in.
    assert!(events.iter().any(|e| matches!(
        &e.event,
        Event::Rerolled { seat: CPT, dice } if dice.len() == 2
    )));
    assert_eq!(game.core.hands.get(CPT).len(), 2);
    assert_eq!(*game.core.reserve.get(CPT), 1);

    let mut exhausted = flying(&rough, &[3, 3], &[3]).map_err(EngineError::Rules)?;
    let events = put(&mut exhausted, CPT, 0, slot(Comms, 0)).map_err(EngineError::Rules)?;
    assert!(!has(&events, &Event::ReserveDrawn { seat: CPT }));
    assert!(events.iter().any(|e| matches!(
        &e.event,
        Event::Rerolled { seat: CPT, dice } if dice.len() == 1
    )));
    Ok(())
}

#[test]
fn an_active_fault_does_not_stop_a_landing() -> Result<(), RuleError> {
    let faulty = with(plain_with_fault(2, 2), &[ModuleTag::SystemFaults]);
    let mut game = landing(&faulty, &[1, 1], &[1, 1])?;
    activate(&mut game, FaultId::F1);
    configured(&mut game);
    game.core.brake_rating = 2;
    controls(&mut game)?;
    assert_eq!(game.phase, Phase::Finished(Outcome::Landed));
    assert_eq!(
        game.core.modules.faults.as_ref().map(|f| f.active.clone()),
        Some(vec![FaultId::F1])
    );
    Ok(())
}

#[test]
fn a_strong_headwind_stops_the_plane_and_an_empty_row_cannot_train() -> Result<(), RuleError> {
    let mut headwind = with(plain(3, 3), &[ModuleTag::Wind]);
    headwind.wind_reverse = true;
    headwind.tuning.wind_values = vec![6];
    let mut game = flying(&headwind, &[3, 1], &[3, 1])?;
    put(&mut game, CPT, 0, slot(Attitude, 0))?;
    put(&mut game, FO, 0, slot(Attitude, 1))?;
    put(&mut game, CPT, 1, slot(Thrust, 0))?;
    let events = put(&mut game, FO, 1, slot(Thrust, 1))?;
    // 1 + 1 - 6 is clamped to 0.
    assert!(has(
        &events,
        &Event::SpeedResolved {
            speed: 0,
            advance: 0
        }
    ));
    assert_eq!(game.core.route.current, 0);

    let mut game = flying(&with(plain(3, 3), &[ModuleTag::Trainee]), &[4], &[3])?;
    if let Some(trainee) = &mut game.core.modules.trainee {
        trainee.row.clear();
    }
    let train = Action::Train {
        die: DieId(0),
        token_slot: slot(Attitude, 0),
    };
    assert_eq!(
        act(&mut game, CPT, train).err(),
        Some(RuleError::CannotTrain)
    );
    Ok(())
}
