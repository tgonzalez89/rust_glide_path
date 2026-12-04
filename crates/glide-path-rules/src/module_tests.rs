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
use crate::types::{DieId, Seat, SeatRule, ValueSet};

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
        SeatRule::Only(seat),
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
    let scenario = with(plain(3, 3), &[ModuleTag::Fuel]);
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
        fuel.level = 6;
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
fn a_fuel_leak_burns_with_uneven_thrust() -> Result<(), RuleError> {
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
    let scenario = with(plain(2, 2), &[ModuleTag::Trainee]);
    let mut game = flying(&scenario, &[1, 1], &[1, 1])?;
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
    assert!(failures.contains(&WinFailure::TraineeTokensLeft { count: 6 }));
    Ok(())
}

#[test]
fn the_wind_turns_with_the_tilt_and_changes_speed() -> Result<(), RuleError> {
    let scenario = with(plain(4, 3), &[ModuleTag::Crosswind]);
    let mut game = flying(&scenario, &[3, 3], &[4, 3])?;
    put(&mut game, CPT, 0, slot(Attitude, 0))?;
    let events = put(&mut game, FO, 0, slot(Attitude, 1))?;
    // Tilt +1: the dial moves one position, to +1 speed.
    assert!(has(
        &events,
        &Event::DialTurned {
            position: 1,
            modifier: 1
        }
    ));
    put(&mut game, CPT, 1, slot(Thrust, 0))?;
    let events = put(&mut game, FO, 1, slot(Thrust, 1))?;
    assert!(has(
        &events,
        &Event::SpeedResolved {
            speed: 7,
            advance: 1
        }
    ));

    let headwind = with(plain(4, 3), &[ModuleTag::Headwind]);
    let mut game = flying(&headwind, &[3, 3], &[4, 3])?;
    put(&mut game, CPT, 0, slot(Attitude, 0))?;
    put(&mut game, FO, 0, slot(Attitude, 1))?;
    put(&mut game, CPT, 1, slot(Thrust, 0))?;
    let events = put(&mut game, FO, 1, slot(Thrust, 1))?;
    assert!(has(
        &events,
        &Event::SpeedResolved {
            speed: 5,
            advance: 1
        }
    ));
    Ok(())
}

#[test]
fn icy_rungs_need_both_dice_in_order() -> Result<(), RuleError> {
    let scenario = with(plain(3, 3), &[ModuleTag::IcyRunway]);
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
fn an_incomplete_ladder_spoils_the_landing_and_stuck_gear_is_exempt() -> Result<(), RuleError> {
    let scenario = with(plain(2, 2), &[ModuleTag::IcyRunway, ModuleTag::StuckGear]);
    let mut game = flying(&scenario, &[1, 1], &[1, 1])?;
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
    assert!(failures.contains(&WinFailure::IcyLadderIncomplete));
    assert!(failures.contains(&WinFailure::FlapsNotDeployed));
    assert!(!failures.contains(&WinFailure::GearNotDown));
    assert_eq!(game.core.low, 5);
    Ok(())
}

#[test]
fn engines_out_set_dice_aside_and_drift_forward() -> Result<(), EngineError<RuleError>> {
    let scenario = with(plain(3, 3), &[ModuleTag::EngineOut]);
    let (mut engine, _) = Engine::<GlidePath>::new(scenario, 2).map_err(EngineError::Rules)?;
    engine.submit(CPT, Action::Ready, Duration::ZERO)?;
    engine.submit(FO, Action::Ready, Duration::ZERO)?;
    assert_eq!(engine.status(), Status::Awaiting(vec![CPT, FO]));
    assert!(matches!(engine.state().phase, Phase::SetAside { .. }));
    for seat in Seat::ALL {
        engine.submit(seat, Action::SetAside { die: DieId(3) }, Duration::ZERO)?;
    }
    assert_eq!(engine.state().core.hands.get(CPT).len(), 3);
    assert!(matches!(engine.state().phase, Phase::Placement { .. }));

    // Thrust is blocked and not needed; the plane advances by itself at the round's end.
    let scenario = with(plain(3, 3), &[ModuleTag::EngineOut]);
    let mut game = flying(&scenario, &[3, 1], &[3, 1]).map_err(EngineError::Rules)?;
    assert_eq!(
        put(&mut game, CPT, 1, slot(Thrust, 0)).err(),
        Some(RuleError::Blocked(slot(Thrust, 0)))
    );
    for (seat, die, at) in [
        (CPT, 0, slot(Attitude, 0)),
        (FO, 0, slot(Attitude, 1)),
        (CPT, 1, slot(Comms, 0)),
        (FO, 1, slot(Comms, 1)),
    ] {
        put(&mut game, seat, die, at).map_err(EngineError::Rules)?;
    }
    assert_eq!(game.core.route.current, 1);
    assert!(matches!(game.phase, Phase::Briefing { .. }));
    Ok(())
}

#[test]
fn engines_out_land_with_no_speed() -> Result<(), RuleError> {
    let scenario = with(plain(2, 2), &[ModuleTag::EngineOut]);
    let mut game = flying(&scenario, &[3, 1], &[3, 1])?;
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
    let mut scenario = with(scenario(faulty, 3), &[ModuleTag::SystemFaults]);
    scenario.faults = vec![FaultId::F3];
    let (mut engine, _) = Engine::<GlidePath>::new(scenario.clone(), 1)
        .map_err(|_| RuleError::Internal("no game"))?;
    let _ = engine.submit(CPT, Action::Ready, Duration::ZERO);
    let events = engine
        .submit(FO, Action::Ready, Duration::ZERO)
        .map_err(|_| RuleError::Internal("not ready"))?;
    assert!(
        events
            .iter()
            .any(|e| e.event == Event::FaultRevealed { fault: FaultId::F3 })
    );
    assert!(engine.state().core.panel.slot(FaultId::F3.slot()).is_some());

    let mut game = flying(&scenario, &[1, 3], &[4, 2])?;
    game.core = engine.state().core.clone();
    hand(&mut game.core, CPT, &[1, 3]);
    hand(&mut game.core, FO, &[4, 2]);
    let events = put(&mut game, CPT, 0, slot(Gear, 0))?;
    assert!(has(
        &events,
        &Event::Disabled {
            slot: slot(Gear, 0)
        }
    ));
    assert_eq!(game.core.low, 5);
    // An FO 4 clears F3; the die stays on the token for the round.
    let events = put(&mut game, FO, 0, FaultId::F3.slot())?;
    assert!(has(&events, &Event::FaultCleared { fault: FaultId::F3 }));
    put(&mut game, CPT, 1, slot(Gear, 1))?;
    assert_eq!(game.core.low, 6);
    game.core.panel.clear();
    assert!(game.core.panel.slot(FaultId::F3.slot()).is_none());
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
    let mut game = flying(&scenario(quiet, 3), &[3, 2, 1], &[3, 1])?;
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
fn a_die_on_a_disabled_rung_never_counts() -> Result<(), RuleError> {
    let mut scenario = with(
        plain(3, 3),
        &[ModuleTag::IcyRunway, ModuleTag::SystemFaults],
    );
    scenario.faults = vec![FaultId::F2];
    // Both dice while F2 is active: nothing happens.
    let mut game = flying(&scenario, &[2], &[2])?;
    activate(&mut game, FaultId::F2);
    put(&mut game, CPT, 0, slot(IcyRung, 0))?;
    let events = put(&mut game, FO, 0, slot(IcyRung, 1))?;
    assert!(
        !events
            .iter()
            .any(|e| matches!(e.event, Event::RungCompleted { .. }))
    );
    assert_eq!(game.core.modules.icy.as_ref().map(|i| i.completed), Some(0));

    // One die while F2 is active, F2 cleared, then the partner's matching die: the dead die
    // still doesn't count.
    let mut game = flying(&scenario, &[2, 5], &[2, 2])?;
    activate(&mut game, FaultId::F2);
    put(&mut game, CPT, 0, slot(IcyRung, 0))?;
    put(&mut game, FO, 1, slot(Comms, 1))?;
    let events = put(&mut game, CPT, 1, FaultId::F2.slot())?;
    assert!(has(&events, &Event::FaultCleared { fault: FaultId::F2 }));
    let events = put(&mut game, FO, 0, slot(IcyRung, 1))?;
    assert!(
        !events
            .iter()
            .any(|e| matches!(e.event, Event::RungCompleted { .. }))
    );
    assert_eq!(game.core.modules.icy.as_ref().map(|i| i.completed), Some(0));
    assert_eq!(game.core.brake_rating, 0);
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
    let mut game = flying(&scenario(quiet, 3), &[3, 4], &[3, 4])?;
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
    let mut game = landing(&tank, &[1, 1], &[1, 1])?;
    set_fuel(&mut game, 6);
    controls(&mut game)?;
    assert_eq!(
        game.phase,
        Phase::Finished(Outcome::Lost(LossReason::OutOfFuel))
    );

    // A die on the Fuel slot that burns the last of it.
    let mut game = flying(&with(plain(3, 3), &[ModuleTag::Fuel]), &[3], &[1])?;
    set_fuel(&mut game, 3);
    put(&mut game, CPT, 0, slot(Fuel, 0))?;
    assert_eq!(fuel(&game), 0);
    assert_eq!(
        game.phase,
        Phase::Finished(Outcome::Lost(LossReason::OutOfFuel))
    );

    // A leak burns on the final round's Thrust too.
    let leak = with(plain(2, 2), &[ModuleTag::FuelLeak]);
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
fn the_whole_ladder_in_one_round_brakes_at_six() -> Result<(), RuleError> {
    let icy = with(plain(2, 2), &[ModuleTag::IcyRunway]);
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
    // Speed 6 against brakes 6 with the ladder complete: a clean landing.
    assert_eq!(game.phase, Phase::Finished(Outcome::Landed));
    Ok(())
}

#[test]
fn the_timer_runs_in_rerolls_and_cross_checks_only() -> Result<(), RuleError> {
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
                window: Window::CrossCheck { by: CPT },
                waiting: vec![FO],
            },
            minute,
        ),
        (
            Phase::Window {
                window: Window::CalmVoice {
                    fault: FaultId::F1,
                    first: CPT,
                },
                waiting: vec![CPT, FO],
            },
            None,
        ),
        (
            Phase::SetAside {
                next: CPT,
                done: Vec::new(),
            },
            None,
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
fn low_visibility_with_engines_out_or_turbulence() -> Result<(), EngineError<RuleError>> {
    let mut foggy = with(plain(3, 3), &[ModuleTag::EngineOut]);
    if let Some(step) = foggy.descent.steps.first_mut() {
        step.weather = vec![Weather::LowVisibility];
    }
    let (mut engine, _) = Engine::<GlidePath>::new(foggy, 4).map_err(EngineError::Rules)?;
    engine.submit(CPT, Action::Ready, Duration::ZERO)?;
    engine.submit(FO, Action::Ready, Duration::ZERO)?;
    // Nothing to set aside: the die that would be is the reserve's last.
    assert!(matches!(engine.state().phase, Phase::Placement { .. }));
    let view = engine.view(CPT);
    assert_eq!((view.hand.len(), view.reserve), (2, 1));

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
    Ok(())
}

#[test]
fn an_active_fault_does_not_stop_a_landing() -> Result<(), RuleError> {
    let mut faulty = with(plain(2, 2), &[ModuleTag::SystemFaults]);
    faulty.faults = vec![FaultId::F1];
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
    let mut headwind = with(plain(3, 3), &[ModuleTag::Headwind]);
    headwind.tuning.crosswind = vec![6];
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
