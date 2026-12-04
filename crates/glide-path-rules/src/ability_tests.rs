//! Scripted checks of each special ability (rules §7).

use std::time::Duration;

use tabletop_core::choice::{ActionTree, Choice};
use tabletop_core::{Engine, EngineError, Events, Game, Status};

use crate::abilities::{Abilities, AbilityId, AbilityState, AbilityUse};
use crate::data::{ModuleTag, Scenario};
use crate::events::Event;
use crate::flight::{RouteEvent, Segment};
use crate::game::{Action, GlidePath, Phase, Window};
use crate::modules::FaultId;
use crate::outcome::RuleError;
use crate::state::Core;
use crate::testing::{CPT, FO, act, clear, hand, has, placing, put, scenario, slot};
use crate::types::StationKind::{Attitude, Comms, Focus, Gear, Thrust};
use crate::types::{DieId, Seat};
use crate::view::Step;

/// A game in Placement (Captain first) with these abilities and hands.
fn flying(
    segments: Vec<Segment>,
    abilities: &[AbilityId],
    cpt: &[u8],
    fo: &[u8],
) -> Result<GlidePath, RuleError> {
    let mut game = placing(Core::new(&scenario(segments, 3))?, cpt, fo);
    game.core.abilities = Abilities {
        in_play: abilities.to_vec(),
        ..Abilities::default()
    };
    Ok(game)
}

fn using(
    game: &mut GlidePath,
    seat: Seat,
    ability: AbilityUse,
) -> Result<Events<GlidePath>, RuleError> {
    act(game, seat, Action::UseAbility(ability))
}

fn chosen(mut scenario: Scenario, abilities: &[AbilityId]) -> Scenario {
    scenario.abilities = u8::try_from(abilities.len()).unwrap_or(0);
    scenario.chosen = abilities.to_vec();
    scenario
}

#[test]
fn chosen_abilities_are_dealt_and_spare_thermos_starts_with_focus() -> Result<(), RuleError> {
    let scenario = chosen(scenario(clear(3), 3), &[AbilityId::SpareThermos]);
    let (engine, events) =
        Engine::<GlidePath>::new(scenario, 1).map_err(|_| RuleError::Internal("no game"))?;
    assert!(events.iter().any(|e| e.event
        == Event::AbilitiesDealt {
            abilities: vec![AbilityId::SpareThermos]
        }));
    assert_eq!(engine.state().core.focus, 1);
    assert_eq!(engine.state().core.focus_capacity(), 4);

    let mut game = flying(clear(3), &[AbilityId::SpareThermos], &[1, 1, 1, 1], &[1])?;
    game.core.focus = 3;
    put(&mut game, CPT, 0, slot(Focus, 0))?;
    assert_eq!(game.core.focus, 4);
    Ok(())
}

#[test]
fn tower_liaison_reaches_one_segment_further() -> Result<(), RuleError> {
    let mut busy = clear(4);
    if let Some(far) = busy.get_mut(3) {
        far.traffic = 1;
    }
    let mut plain = flying(busy.clone(), &[], &[3], &[3])?;
    let far = Action::PlaceFar {
        die: DieId(0),
        slot: slot(Comms, 0),
        focus: 0,
    };
    assert_eq!(
        act(&mut plain, CPT, far.clone()).err(),
        Some(RuleError::NotAvailable(AbilityId::TowerLiaison))
    );

    let mut game = flying(busy, &[AbilityId::TowerLiaison], &[3], &[3])?;
    let view = game.view(CPT);
    let reach = view.options(&[
        Step::Die(
            view.hand
                .first()
                .copied()
                .ok_or(RuleError::Internal("no die"))?,
        ),
        Step::Slot(slot(Comms, 0)),
    ]);
    assert_eq!(
        reach.iter().map(|c| c.step().clone()).collect::<Vec<_>>(),
        vec![Step::Ahead(2), Step::Ahead(3)]
    );
    let events = act(&mut game, CPT, far)?;
    assert!(has(&events, &Event::TrafficCleared { segment: 3 }));
    Ok(())
}

#[test]
fn steady_hands_softens_this_rounds_attitude() -> Result<(), RuleError> {
    let mut game = flying(clear(3), &[AbilityId::SteadyHands], &[2, 4], &[5, 4])?;
    using(&mut game, CPT, AbilityUse::SteadyHands)?;
    assert_eq!(
        using(&mut game, CPT, AbilityUse::SteadyHands).err(),
        Some(RuleError::NotAvailable(AbilityId::SteadyHands))
    );
    // Using it does not end the turn.
    put(&mut game, CPT, 0, slot(Attitude, 0))?;
    let events = put(&mut game, FO, 0, slot(Attitude, 1))?;
    assert!(has(
        &events,
        &Event::AbilityApplied {
            ability: AbilityId::SteadyHands
        }
    ));
    // 5 - 2 = 3, softened to 2.
    assert_eq!(game.core.tilt, 2);
    Ok(())
}

#[test]
fn second_look_and_mirror_image_change_a_die() -> Result<(), RuleError> {
    let abilities = [AbilityId::SecondLook, AbilityId::MirrorImage];
    let mut game = flying(clear(3), &abilities, &[2, 3], &[4])?;
    let events = using(&mut game, CPT, AbilityUse::MirrorImage { die: DieId(0) })?;
    assert!(
        events
            .iter()
            .any(|e| e.audience == tabletop_core::Audience::Only(CPT)
                && matches!(e.event, Event::DieTurned { .. }))
    );
    assert_eq!(game.core.hands.get(CPT).first().map(|d| d.value), Some(5));
    assert_eq!(
        using(&mut game, CPT, AbilityUse::MirrorImage { die: DieId(1) }).err(),
        Some(RuleError::NotAvailable(AbilityId::MirrorImage))
    );
    let events = using(&mut game, CPT, AbilityUse::SecondLook { die: DieId(1) })?;
    assert!(has(
        &events,
        &Event::RerollCount {
            seat: CPT,
            count: 1
        }
    ));
    assert_eq!(
        using(&mut game, CPT, AbilityUse::SecondLook { die: DieId(1) }).err(),
        Some(RuleError::NotAvailable(AbilityId::SecondLook))
    );
    // Each pilot has their own Second Look; not on the partner's turn.
    assert_eq!(
        using(&mut game, FO, AbilityUse::SecondLook { die: DieId(0) }).err(),
        Some(RuleError::NotNow)
    );
    assert!(game.core.abilities.available(AbilityId::SecondLook, FO));
    Ok(())
}

#[test]
fn feathered_throttle_holds_back_close_thrust() -> Result<(), RuleError> {
    let mut game = flying(clear(4), &[AbilityId::FeatheredThrottle], &[4, 3], &[5, 3])?;
    using(&mut game, CPT, AbilityUse::FeatheredThrottle)?;
    put(&mut game, CPT, 0, slot(Thrust, 0))?;
    let events = put(&mut game, FO, 0, slot(Thrust, 1))?;
    // Speed 9 > 8 would advance 2; the dice are 1 apart, so 1.
    assert!(has(
        &events,
        &Event::SpeedResolved {
            speed: 9,
            advance: 1
        }
    ));
    assert_eq!(game.core.route.current, 1);

    let mut apart = flying(clear(4), &[AbilityId::FeatheredThrottle], &[3, 3], &[6, 3])?;
    using(&mut apart, CPT, AbilityUse::FeatheredThrottle)?;
    put(&mut apart, CPT, 0, slot(Thrust, 0))?;
    let events = put(&mut apart, FO, 0, slot(Thrust, 1))?;
    assert!(has(
        &events,
        &Event::SpeedResolved {
            speed: 9,
            advance: 2
        }
    ));
    Ok(())
}

#[test]
fn cross_check_lets_the_partner_use_comms_out_of_turn() -> Result<(), RuleError> {
    let mut busy = clear(3);
    if let Some(next) = busy.get_mut(1) {
        next.traffic = 1;
    }
    let mut game = flying(busy, &[AbilityId::CrossCheck], &[1, 3, 3], &[2, 3, 3])?;
    let events = put(&mut game, CPT, 0, slot(Gear, 0))?;
    assert!(has(
        &events,
        &Event::WindowOpened {
            ability: AbilityId::CrossCheck,
            seats: vec![FO]
        }
    ));
    assert_eq!(game.status(), Status::Awaiting(vec![FO]));
    let view = game.view(FO);
    assert!(
        view.options(&[])
            .iter()
            .any(|c| matches!(c, Choice::Done(Step::Pass, Action::Pass)))
    );
    assert_eq!(
        put(&mut game, FO, 1, slot(Attitude, 1)).err(),
        Some(RuleError::CommsOnly)
    );
    let events = put(&mut game, FO, 0, slot(Comms, 1))?;
    assert!(has(&events, &Event::TrafficCleared { segment: 1 }));
    // The turn order is unchanged: after the Captain, the FO.
    assert!(matches!(game.phase, Phase::Placement { active: FO, .. }));
    // Once per round: a second Gear die opens no window.
    put(&mut game, FO, 1, slot(Attitude, 1))?;
    hand(&mut game.core, CPT, &[3, 3, 4]);
    put(&mut game, CPT, 2, slot(Gear, 1))?;
    assert!(matches!(game.phase, Phase::Placement { active: FO, .. }));
    Ok(())
}

#[test]
fn cross_check_can_be_declined() -> Result<(), RuleError> {
    let mut game = flying(clear(3), &[AbilityId::CrossCheck], &[1, 3], &[2, 3])?;
    put(&mut game, CPT, 0, slot(Gear, 0))?;
    act(&mut game, FO, Action::Pass)?;
    assert!(matches!(game.phase, Phase::Placement { active: FO, .. }));
    assert!(game.core.abilities.available(AbilityId::CrossCheck, FO));
    Ok(())
}

#[test]
fn calm_voice_cancels_a_revealed_fault() -> Result<(), EngineError<RuleError>> {
    let mut faulty = clear(3);
    if let Some(first) = faulty.first_mut() {
        first.events.push(RouteEvent::Fault);
    }
    let mut setup = chosen(scenario(faulty, 3), &[AbilityId::CalmVoice]);
    setup.modules = vec![ModuleTag::SystemFaults];
    setup.faults = vec![FaultId::F1];

    let (mut engine, _) = Engine::<GlidePath>::new(setup.clone(), 1).map_err(EngineError::Rules)?;
    engine.submit(CPT, Action::Ready, Duration::ZERO)?;
    engine.submit(FO, Action::Ready, Duration::ZERO)?;
    assert!(matches!(
        engine.state().phase,
        Phase::Window {
            window: Window::CalmVoice { .. },
            ..
        }
    ));
    assert_eq!(engine.status(), Status::Awaiting(vec![CPT, FO]));
    let events = engine.submit(
        FO,
        Action::UseAbility(AbilityUse::CalmVoice),
        Duration::ZERO,
    )?;
    assert!(
        events
            .iter()
            .any(|e| e.event == Event::FaultCancelled { fault: FaultId::F1 })
    );
    let core = &engine.state().core;
    assert!(core.panel.slot(FaultId::F1.slot()).is_none());
    assert!(!core.modules.disabled(slot(Focus, 0)));
    assert!(matches!(engine.state().phase, Phase::Placement { .. }));

    // Both pilots may pass: the fault stays.
    let (mut engine, _) = Engine::<GlidePath>::new(setup, 1).map_err(EngineError::Rules)?;
    engine.submit(CPT, Action::Ready, Duration::ZERO)?;
    engine.submit(FO, Action::Ready, Duration::ZERO)?;
    engine.submit(CPT, Action::Pass, Duration::ZERO)?;
    assert_eq!(engine.status(), Status::Awaiting(vec![FO]));
    engine.submit(FO, Action::Pass, Duration::ZERO)?;
    assert!(engine.state().core.modules.disabled(slot(Focus, 0)));
    assert!(matches!(engine.state().phase, Phase::Placement { .. }));
    Ok(())
}

#[test]
fn the_view_tells_where_each_ability_stands() -> Result<(), RuleError> {
    let mut game = flying(
        clear(3),
        &[AbilityId::SteadyHands, AbilityId::TowerLiaison],
        &[2, 4],
        &[5, 4],
    )?;
    let state = |game: &GlidePath, ability| game.view(CPT).ability_state(ability);
    assert_eq!(
        state(&game, AbilityId::TowerLiaison),
        Some(AbilityState::Passive)
    );
    assert_eq!(
        state(&game, AbilityId::SteadyHands),
        Some(AbilityState::Ready)
    );
    assert_eq!(state(&game, AbilityId::CalmVoice), None);
    using(&mut game, CPT, AbilityUse::SteadyHands)?;
    assert_eq!(
        state(&game, AbilityId::SteadyHands),
        Some(AbilityState::Armed)
    );
    put(&mut game, CPT, 0, slot(Attitude, 0))?;
    put(&mut game, FO, 0, slot(Attitude, 1))?;
    // Spent when its pair resolved; back next round.
    assert_eq!(
        state(&game, AbilityId::SteadyHands),
        Some(AbilityState::Used)
    );
    Ok(())
}

/// A game of `modules` in Placement with this ability and these hands.
fn equipped(
    modules: &[ModuleTag],
    ability: AbilityId,
    cpt: &[u8],
    fo: &[u8],
) -> Result<GlidePath, RuleError> {
    let mut setup = scenario(clear(3), 3);
    setup.modules = modules.to_vec();
    let mut game = placing(Core::new(&setup)?, cpt, fo);
    game.core.abilities = Abilities {
        in_play: vec![ability],
        ..Abilities::default()
    };
    Ok(game)
}

#[test]
fn abilities_at_their_limits() -> Result<(), RuleError> {
    // Steady Hands on dice one apart: no tilt at all.
    let mut game = flying(clear(3), &[AbilityId::SteadyHands], &[3, 1], &[4, 1])?;
    using(&mut game, CPT, AbilityUse::SteadyHands)?;
    put(&mut game, CPT, 0, slot(Attitude, 0))?;
    let events = put(&mut game, FO, 0, slot(Attitude, 1))?;
    assert!(has(
        &events,
        &Event::AbilityApplied {
            ability: AbilityId::SteadyHands
        }
    ));
    assert_eq!(game.core.tilt, 0);

    // Feathered Throttle can't be armed for the final round, nor with the engines out.
    let mut last = flying(clear(3), &[AbilityId::FeatheredThrottle], &[3], &[3])?;
    last.core.descent.current = last.core.descent.ground();
    assert_eq!(
        using(&mut last, CPT, AbilityUse::FeatheredThrottle).err(),
        Some(RuleError::NotNow)
    );
    let mut out = equipped(
        &[ModuleTag::EngineOut],
        AbilityId::FeatheredThrottle,
        &[3],
        &[3],
    )?;
    assert_eq!(
        using(&mut out, CPT, AbilityUse::FeatheredThrottle).err(),
        Some(RuleError::NotNow)
    );

    // A trainee token on Gear opens Cross-Check like a die would.
    let mut game = equipped(&[ModuleTag::Trainee], AbilityId::CrossCheck, &[4], &[3])?;
    if let Some(trainee) = &mut game.core.modules.trainee {
        trainee.row = vec![1, 2, 3, 4, 5, 6];
    }
    act(
        &mut game,
        CPT,
        Action::Train {
            die: DieId(0),
            token_slot: slot(Gear, 0),
        },
    )?;
    assert_eq!(
        game.phase,
        Phase::Window {
            window: Window::CrossCheck { by: CPT },
            waiting: vec![FO]
        }
    );
    Ok(())
}
