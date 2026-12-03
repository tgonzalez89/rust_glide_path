//! Scripted checks of each module (rules §8).

use std::time::Duration;

use tabletop_core::{Ctx, Engine, EngineError, Events, Game, GameRng, Status};

use crate::data::{ModuleTag, Scenario};
use crate::events::Event;
use crate::flight::{RouteEvent, Segment, Weather};
use crate::game::{Action, GlidePath, Phase};
use crate::modules::{FaultId, Trainee};
use crate::outcome::{LossReason, Outcome, RuleError, WinFailure};
use crate::state::Core;
use crate::state::testing::{hand, rng, scenario, segment};
use crate::types::StationKind::{
    Attitude, Comms, Fault, Focus, Fuel, Gear, IcyRung, Thrust, Training,
};
use crate::types::{DieId, Seat, SlotId, StationKind};

const CPT: Seat = Seat::Captain;
const FO: Seat = Seat::FirstOfficer;

fn slot(station: StationKind, index: u8) -> SlotId {
    SlotId::new(station, index)
}

fn with(mut scenario: Scenario, modules: &[ModuleTag]) -> Scenario {
    scenario.modules = modules.to_vec();
    scenario
}

/// A game of `scenario` in Placement (Captain first) with chosen hands.
fn placing(scenario: &Scenario, cpt: &[u8], fo: &[u8]) -> Result<GlidePath, RuleError> {
    let mut game = GlidePath {
        core: Core::new(scenario)?,
        phase: Phase::Placement {
            active: CPT,
            retried: false,
        },
    };
    hand(&mut game.core, CPT, cpt);
    hand(&mut game.core, FO, fo);
    Ok(game)
}

fn act_at(
    game: &mut GlidePath,
    seat: Seat,
    action: Action,
    now: Duration,
) -> Result<Events<GlidePath>, RuleError> {
    let mut rng: GameRng = rng();
    game.apply(seat, action, &mut Ctx { rng: &mut rng, now })
}

fn act(game: &mut GlidePath, seat: Seat, action: Action) -> Result<Events<GlidePath>, RuleError> {
    act_at(game, seat, action, Duration::ZERO)
}

fn put(
    game: &mut GlidePath,
    seat: Seat,
    die: u8,
    at: SlotId,
) -> Result<Events<GlidePath>, RuleError> {
    act(
        game,
        seat,
        Action::PlaceDie {
            die: DieId(die),
            slot: at,
            focus: 0,
        },
    )
}

fn has(events: &Events<GlidePath>, wanted: &Event) -> bool {
    events.iter().any(|e| e.event == *wanted)
}

fn plain(segments: usize, steps: usize) -> Scenario {
    scenario((0..segments).map(|_| segment(0)).collect(), steps)
}

fn fuel(game: &GlidePath) -> i16 {
    game.core.modules.fuel.as_ref().map_or(0, |f| f.level)
}

#[test]
fn fuel_burns_on_its_slot_and_without_it() -> Result<(), RuleError> {
    let scenario = with(plain(3, 3), &[ModuleTag::Fuel]);
    let mut game = placing(&scenario, &[3, 2], &[3, 1])?;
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

    let mut starved = placing(&scenario, &[3, 1], &[3, 1])?;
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
    let mut game = placing(&scenario, &[3, 2], &[3, 5])?;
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
    let mut game = placing(&scenario, &[1, 4], &[3])?;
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
    let mut game = placing(&scenario, &[1, 1], &[1, 1])?;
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
    let mut game = placing(&scenario, &[3, 3], &[4, 3])?;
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
    let mut game = placing(&headwind, &[3, 3], &[4, 3])?;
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
    let mut game = placing(&scenario, &[3, 2, 2, 6], &[2, 2, 3, 6])?;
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
    let mut game = placing(&scenario, &[1, 1], &[1, 1])?;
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
    let mut game = placing(&scenario, &[3, 1], &[3, 1]).map_err(EngineError::Rules)?;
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
    let mut game = placing(&scenario, &[3, 1], &[3, 1])?;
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
    let mut game = placing(&scenario, &[3, 3, 1], &[3, 3])?;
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

    let mut late = placing(&scenario, &[3, 3], &[3, 3])?;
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

    let mut game = placing(&scenario, &[1, 3], &[4, 2])?;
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
    let events = put(&mut game, FO, 0, slot(Fault, FaultId::F3 as u8))?;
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
    let mut game = placing(&bumpy, &[3, 3, 3], &[3]).map_err(EngineError::Rules)?;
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
    let mut game = placing(&scenario(quiet, 3), &[3, 2, 1], &[3, 1])?;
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
