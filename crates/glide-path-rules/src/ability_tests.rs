//! Tests for the special abilities and their interactions.

use tabletop_core::{Audience, Game, LegalActions, Reversal, Status};

use crate::abilities::{Abilities, AbilityId, AbilityUse};
use crate::events::Event;
use crate::game::{Action, Phase, Window};
use crate::outcome::RuleError;
use crate::testing::{CPT, FO, act, clear, core, placing, put, slot};
use crate::types::{DieId, StationKind};

fn with(abilities: &[AbilityId]) -> crate::game::GlidePath {
    let mut state = core(clear(5), 4);
    state.abilities = Abilities {
        in_play: abilities.to_vec(),
        ..Abilities::default()
    };
    placing(state, &[1, 3, 3, 4], &[2, 3, 3, 5])
}

#[test]
fn anticipation_is_once_per_round_before_first_placement() -> Result<(), RuleError> {
    let mut game = with(&[AbilityId::Anticipation]);
    let action = Action::UseAbility(AbilityUse::Anticipation { die: DieId(0) });
    assert_eq!(game.reversal(CPT, &action), Reversal::Never);
    assert!(matches!(
        act(&mut game, FO, action.clone()),
        Err(RuleError::NotNow)
    ));
    let events = act(&mut game, CPT, action.clone())?;
    assert!(
        events
            .iter()
            .any(|e| matches!(e.audience, Audience::Only(CPT))
                && matches!(e.event, Event::Rerolled { .. }))
    );
    assert!(matches!(
        act(&mut game, CPT, action),
        Err(RuleError::NotAvailable(AbilityId::Anticipation))
    ));
    game.core.abilities.new_round();
    put(&mut game, CPT, 1, slot(StationKind::Attitude, 0))?;
    game.phase = Phase::Placement {
        active: CPT,
        retried: false,
    };
    assert!(matches!(
        act(
            &mut game,
            CPT,
            Action::UseAbility(AbilityUse::Anticipation { die: DieId(2) })
        ),
        Err(RuleError::NotNow)
    ));
    Ok(())
}

#[test]
fn adaptation_is_per_pilot_per_game() -> Result<(), RuleError> {
    let mut game = with(&[AbilityId::Adaptation]);
    let flip = Action::UseAbility(AbilityUse::Adaptation { die: DieId(1) });
    act(&mut game, CPT, flip.clone())?;
    assert_eq!(game.core.hands.get(CPT).get(1).map(|d| d.value), Some(4));
    assert!(matches!(
        act(&mut game, CPT, flip.clone()),
        Err(RuleError::NotAvailable(AbilityId::Adaptation))
    ));
    game.phase = Phase::Placement {
        active: FO,
        retried: false,
    };
    act(&mut game, FO, flip.clone())?;
    assert_eq!(game.core.hands.get(FO).get(1).map(|d| d.value), Some(4));
    game.core.abilities.new_round();
    assert!(matches!(
        act(&mut game, FO, flip),
        Err(RuleError::NotAvailable(AbilityId::Adaptation))
    ));
    Ok(())
}

#[test]
fn equal_dice_gain_tokens_only_when_available() -> Result<(), RuleError> {
    let mut game = with(&[AbilityId::Mastery, AbilityId::Control]);
    for (seat, die, at) in [
        (CPT, 1, slot(StationKind::Attitude, 0)),
        (FO, 1, slot(StationKind::Attitude, 1)),
        (CPT, 2, slot(StationKind::Thrust, 0)),
        (FO, 2, slot(StationKind::Thrust, 1)),
    ] {
        put(&mut game, seat, die, at)?;
    }
    assert_eq!(game.core.focus, 1);
    assert_eq!(game.core.retry, 1);
    assert_eq!(game.core.retry_supply, game.core.tuning.retry_tokens - 1);

    let mut full = with(&[AbilityId::Mastery, AbilityId::Control]);
    full.core.focus = full.core.focus_capacity();
    full.core.retry_supply = 0;
    for (seat, die, at) in [
        (CPT, 1, slot(StationKind::Attitude, 0)),
        (FO, 1, slot(StationKind::Attitude, 1)),
        (CPT, 2, slot(StationKind::Thrust, 0)),
        (FO, 2, slot(StationKind::Thrust, 1)),
    ] {
        put(&mut full, seat, die, at)?;
    }
    assert_eq!(full.core.focus, full.core.focus_capacity());
    assert_eq!(full.core.retry, 0);
    Ok(())
}

#[test]
fn working_together_exchanges_values_privately_and_restores_turn() -> Result<(), RuleError> {
    let mut game = with(&[AbilityId::WorkingTogether]);
    let start = Action::UseAbility(AbilityUse::WorkingTogether { die: DieId(0) });
    assert!(game.view(FO).legal_actions().contains(&start));
    act(&mut game, FO, start)?;
    assert!(matches!(
        game.view(CPT).phase,
        Phase::Window {
            window: Window::WorkingTogether {
                by: FO,
                value: 2,
                ..
            },
            ..
        }
    ));
    assert!(matches!(
        game.phase,
        Phase::Window {
            window: Window::WorkingTogether { by: FO, .. },
            ..
        }
    ));
    let events = act(&mut game, CPT, Action::ExchangeDie { die: DieId(1) })?;
    assert_eq!(game.core.hands.get(FO).first().map(|d| d.value), Some(3));
    assert_eq!(game.core.hands.get(CPT).get(1).map(|d| d.value), Some(2));
    assert!(events.iter().all(|e| {
        e.event
            .reveals_hand()
            .is_none_or(|seat| e.audience == Audience::Only(seat))
    }));
    assert!(matches!(game.phase, Phase::Placement { active: CPT, .. }));
    assert!(
        !game
            .core
            .abilities
            .available(AbilityId::WorkingTogether, CPT)
    );
    game.core.abilities.new_round();
    game.core.hands.get_mut(FO).clear();
    assert!(matches!(
        act(
            &mut game,
            CPT,
            Action::UseAbility(AbilityUse::WorkingTogether { die: DieId(0) })
        ),
        Err(RuleError::NotNow)
    ));
    Ok(())
}

#[test]
fn abilities_reassign_a_turn_when_the_active_die_no_longer_fits() -> Result<(), RuleError> {
    let restricted = |game: &mut crate::game::GlidePath| {
        crate::testing::hand(&mut game.core, CPT, &[6]);
        crate::testing::hand(&mut game.core, FO, &[1, 2]);
        for target in &mut game.core.panel.slots {
            if target.id != slot(StationKind::Gear, 2) && target.id != slot(StationKind::Flaps, 0) {
                target.occupant = Some(crate::panel::Placed::new(CPT, 1));
            }
        }
        game.phase = Phase::Placement {
            active: CPT,
            retried: true,
        };
    };

    let mut game = with(&[AbilityId::Adaptation]);
    restricted(&mut game);
    act(
        &mut game,
        CPT,
        Action::UseAbility(AbilityUse::Adaptation { die: DieId(0) }),
    )?;
    assert!(matches!(
        game.phase,
        Phase::Placement {
            active: FO,
            retried: false
        }
    ));
    assert!(game.view(FO).legal_actions().iter().any(|action| matches!(
        action, Action::PlaceDie { slot: at, .. } if *at == slot(StationKind::Flaps, 0)
    )));

    let mut game = with(&[AbilityId::WorkingTogether]);
    restricted(&mut game);
    game.core.modules.radio_silence = true;
    game.core
        .route
        .segments
        .first_mut()
        .ok_or(RuleError::Internal("missing route segment"))?
        .events
        .push(crate::flight::RouteEvent::RadioSilence);
    act(
        &mut game,
        FO,
        Action::UseAbility(AbilityUse::WorkingTogether { die: DieId(0) }),
    )?;
    let exchange = Action::ExchangeDie { die: DieId(0) };
    assert_eq!(game.reversal(CPT, &exchange), Reversal::Never);
    act(&mut game, CPT, exchange)?;
    assert!(matches!(
        game.phase,
        Phase::Placement {
            active: FO,
            retried: false
        }
    ));
    assert!(game.view(FO).legal_actions().iter().any(|action| matches!(
        action, Action::PlaceDie { slot: at, .. } if *at == slot(StationKind::Flaps, 0)
    )));
    Ok(())
}

fn stalled_game(abilities: &[AbilityId]) -> Result<crate::game::GlidePath, RuleError> {
    let mut game = with(abilities);
    crate::testing::hand(&mut game.core, CPT, &[1]);
    crate::testing::hand(&mut game.core, FO, &[2, 6]);
    let gear = slot(StationKind::Gear, 2);
    let comms = slot(StationKind::Comms, 2);
    for target in &mut game.core.panel.slots {
        if target.id != gear && target.id != comms {
            target.occupant = Some(crate::panel::Placed::new(CPT, 1));
        }
    }
    game.phase = Phase::Placement {
        active: FO,
        retried: false,
    };
    put(&mut game, FO, 0, comms)?;
    Ok(game)
}

#[test]
fn dice_changing_abilities_can_end_a_round_and_trigger_radio_silence() -> Result<(), RuleError> {
    for ability in [AbilityId::Adaptation, AbilityId::WorkingTogether] {
        let mut game = stalled_game(&[ability])?;
        crate::testing::hand(&mut game.core, CPT, &[6]);
        crate::testing::hand(&mut game.core, FO, &[1]);
        game.core.abilities.adapted.push(FO);
        game.phase = Phase::Placement {
            active: CPT,
            retried: false,
        };
        game.core.modules.radio_silence = true;
        game.core
            .route
            .segments
            .first_mut()
            .ok_or(RuleError::Internal("missing route segment"))?
            .events
            .push(crate::flight::RouteEvent::RadioSilence);
        let action = if ability == AbilityId::Adaptation {
            Action::UseAbility(AbilityUse::Adaptation { die: DieId(0) })
        } else {
            act(
                &mut game,
                FO,
                Action::UseAbility(AbilityUse::WorkingTogether { die: DieId(0) }),
            )?;
            Action::ExchangeDie { die: DieId(0) }
        };
        assert_eq!(game.reversal(CPT, &action), Reversal::Never);
        let events = act(&mut game, CPT, action)?;
        assert!(
            events
                .iter()
                .any(|e| matches!(e.event, Event::BriefingSkipped { .. }))
        );
        assert!(
            events
                .iter()
                .any(|e| matches!(e.event, Event::DiceRolled { .. }))
        );
    }
    Ok(())
}

#[test]
fn abilities_can_restore_placement_before_a_stalled_round_ends() -> Result<(), RuleError> {
    let mut game = stalled_game(&[AbilityId::Adaptation])?;
    assert!(matches!(game.phase, Phase::Stalled { .. }));
    act(
        &mut game,
        CPT,
        Action::UseAbility(AbilityUse::Adaptation { die: DieId(0) }),
    )?;
    assert!(matches!(game.phase, Phase::Placement { active: CPT, .. }));
    assert!(game.view(CPT).legal_actions().iter().any(|a| matches!(a,
                Action::PlaceDie { slot: at, .. } if *at == slot(StationKind::Gear, 2))));

    let mut game = stalled_game(&[AbilityId::WorkingTogether])?;
    act(
        &mut game,
        FO,
        Action::UseAbility(AbilityUse::WorkingTogether { die: DieId(1) }),
    )?;
    assert!(matches!(
        game.view(CPT).phase,
        Phase::Window {
            window: Window::WorkingTogether { value: 6, .. },
            ..
        }
    ));
    act(&mut game, CPT, Action::ExchangeDie { die: DieId(0) })?;
    assert!(matches!(game.phase, Phase::Placement { active: CPT, .. }));
    assert_eq!(game.core.hands.get(CPT).first().map(|d| d.value), Some(6));
    Ok(())
}

#[test]
fn both_players_can_decline_a_stalled_round() -> Result<(), RuleError> {
    let mut game = stalled_game(&[AbilityId::Adaptation])?;
    assert!(
        game.view(CPT)
            .legal_actions()
            .contains(&Action::DeclineAbility)
    );
    act(&mut game, CPT, Action::DeclineAbility)?;
    assert!(matches!(game.status(), Status::Awaiting(ref seats) if seats == &[FO]));
    assert!(
        !game
            .view(CPT)
            .legal_actions()
            .contains(&Action::DeclineAbility)
    );
    let events = act(&mut game, FO, Action::DeclineAbility)?;
    assert!(events.iter().any(|e| e.event == Event::NoPlacement));
    assert!(!matches!(game.phase, Phase::Stalled { .. }));
    Ok(())
}

#[test]
fn radio_silence_prevents_undo_when_a_placement_strands_dice() -> Result<(), RuleError> {
    let mut game = stalled_game(&[AbilityId::Adaptation])?;
    game.core.abilities.in_play.clear();
    game.core.modules.radio_silence = true;
    game.core
        .route
        .segments
        .first_mut()
        .ok_or(RuleError::Internal("missing route segment"))?
        .events
        .push(crate::flight::RouteEvent::RadioSilence);
    game.core
        .panel
        .slot_mut(slot(StationKind::Comms, 2))
        .ok_or(RuleError::Internal("missing Comms slot"))?
        .occupant = None;
    crate::testing::hand(&mut game.core, FO, &[2, 6]);
    game.phase = Phase::Placement {
        active: FO,
        retried: false,
    };
    let action = Action::PlaceDie {
        die: DieId(0),
        slot: slot(StationKind::Comms, 2),
        focus: 0,
    };
    assert_eq!(game.reversal(FO, &action), Reversal::Never);
    let events = act(&mut game, FO, action)?;
    assert!(
        events
            .iter()
            .any(|e| matches!(e.event, Event::BriefingSkipped { .. }))
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e.event, Event::DiceRolled { .. }))
    );
    Ok(())
}

#[test]
fn stalled_declines_respect_radio_silence_and_timer() -> Result<(), RuleError> {
    let mut game = stalled_game(&[AbilityId::Adaptation])?;
    game.core.modules.radio_silence = true;
    game.core
        .route
        .segments
        .first_mut()
        .ok_or(RuleError::Internal("missing route segment"))?
        .events
        .push(crate::flight::RouteEvent::RadioSilence);
    act(&mut game, CPT, Action::DeclineAbility)?;
    assert_eq!(game.reversal(FO, &Action::DeclineAbility), Reversal::Never);
    let events = act(&mut game, FO, Action::DeclineAbility)?;
    assert!(
        events
            .iter()
            .any(|e| matches!(e.event, Event::BriefingSkipped { .. }))
    );

    let mut game = stalled_game(&[AbilityId::Adaptation])?;
    game.core.modules.timer = Some(std::time::Duration::from_secs(60));
    assert_eq!(game.deadline(), Some(std::time::Duration::from_secs(60)));
    let mut rng = crate::testing::rng();
    let events = game.on_timeout(&mut crate::testing::ctx(&mut rng));
    assert!(events.iter().any(|e| e.event == Event::TimeUp));
    assert!(matches!(game.phase, Phase::Briefing { .. }));
    Ok(())
}

#[test]
fn retry_tokens_are_conserved_across_track_mastery_and_spending() -> Result<(), RuleError> {
    let mut scenario = crate::testing::scenario(clear(5), 4);
    for (index, step) in scenario.descent.steps.iter_mut().enumerate() {
        step.retry = index == 0 || index == 2;
    }
    let mut state = crate::state::Core::new(&scenario)?;
    state.abilities.in_play.push(AbilityId::Mastery);
    let mut game = placing(state, &[], &[]);
    game.phase = Phase::Briefing { ready: Vec::new() };
    let counts = |game: &crate::game::GlidePath| {
        (
            game.core.descent.steps.iter().filter(|s| s.retry).count(),
            usize::from(game.core.retry_supply),
            usize::from(game.core.retry),
        )
    };
    assert_eq!(counts(&game), (2, 1, 0));
    act(&mut game, CPT, Action::Ready)?;
    act(&mut game, FO, Action::Ready)?;
    assert_eq!(counts(&game), (1, 1, 1));
    crate::testing::hand(&mut game.core, CPT, &[3, 1]);
    crate::testing::hand(&mut game.core, FO, &[3, 1]);
    put(&mut game, CPT, 0, slot(StationKind::Thrust, 0))?;
    put(&mut game, FO, 0, slot(StationKind::Thrust, 1))?;
    assert_eq!(counts(&game), (1, 0, 2));
    act(&mut game, CPT, Action::SpendRetry)?;
    assert_eq!(counts(&game), (1, 1, 1));
    game.core.descent.current = 2;
    game.phase = Phase::Briefing { ready: Vec::new() };
    act(&mut game, CPT, Action::Ready)?;
    act(&mut game, FO, Action::Ready)?;
    assert_eq!(counts(&game), (0, 1, 2));
    Ok(())
}

#[test]
fn late_clearance_returns_skipped_track_tokens_to_supply() -> Result<(), RuleError> {
    let mut scenario = crate::testing::scenario(clear(5), 4);
    scenario.modules.push(crate::ModuleTag::LateClearance);
    scenario.late_clearance_offset = 2;
    for (index, step) in scenario.descent.steps.iter_mut().enumerate() {
        step.retry = index <= 2;
    }
    let state = crate::state::Core::new(&scenario)?;
    assert_eq!(state.retry_supply, 2);
    assert_eq!(state.descent.steps.iter().filter(|s| s.retry).count(), 1);
    let mut game = placing(state, &[], &[]);
    game.phase = Phase::Briefing { ready: Vec::new() };
    act(&mut game, CPT, Action::Ready)?;
    act(&mut game, FO, Action::Ready)?;
    assert_eq!((game.core.retry_supply, game.core.retry), (2, 1));
    Ok(())
}

#[test]
fn mastery_cannot_take_a_token_from_the_altitude_track() -> Result<(), RuleError> {
    let mut scenario = crate::testing::scenario(clear(5), 4);
    for (index, step) in scenario.descent.steps.iter_mut().enumerate() {
        step.retry = index < 3;
    }
    let mut state = crate::state::Core::new(&scenario)?;
    state.abilities.in_play.push(AbilityId::Mastery);
    let mut game = placing(state, &[], &[]);
    game.phase = Phase::Briefing { ready: Vec::new() };
    act(&mut game, CPT, Action::Ready)?;
    act(&mut game, FO, Action::Ready)?;
    crate::testing::hand(&mut game.core, CPT, &[3, 1]);
    crate::testing::hand(&mut game.core, FO, &[3, 1]);
    put(&mut game, CPT, 0, slot(StationKind::Thrust, 0))?;
    put(&mut game, FO, 0, slot(StationKind::Thrust, 1))?;
    assert_eq!((game.core.retry, game.core.retry_supply), (1, 0));
    assert_eq!(
        game.core.descent.steps.iter().filter(|s| s.retry).count(),
        2
    );
    Ok(())
}

#[test]
fn altitude_track_rejects_more_than_three_retry_tokens() {
    let mut scenario = crate::testing::scenario(clear(5), 4);
    for step in &mut scenario.descent.steps {
        step.retry = true;
    }
    assert!(
        scenario
            .validate()
            .is_err_and(|e| e.contains("altitude track"))
    );
}
#[test]
fn synchronisation_uses_an_extra_die_and_ignores_colour() -> Result<(), RuleError> {
    let mut game = with(&[AbilityId::Synchronisation]);
    assert_eq!(
        game.reversal(
            CPT,
            &Action::PlaceDie {
                die: DieId(0),
                slot: slot(StationKind::Gear, 0),
                focus: 0
            }
        ),
        Reversal::WithConsent
    );
    put(&mut game, CPT, 0, slot(StationKind::Gear, 0))?;
    let events = put(&mut game, FO, 0, slot(StationKind::Flaps, 0))?;
    let Phase::Window {
        window: Window::Synchronisation { value, .. },
        ..
    } = game.phase
    else {
        return Err(RuleError::Internal("expected Synchronisation"));
    };
    assert!(
        events
            .iter()
            .any(|e| matches!(e.event, Event::SynchronisationRolled { .. }))
    );
    let target = slot(StationKind::Attitude, 0);
    let action = Action::PlaceTraffic {
        slot: target,
        focus: 0,
    };
    assert!(game.view(FO).legal_actions().contains(&action));
    assert!(matches!(
        act(&mut game, CPT, action.clone()),
        Err(RuleError::NotNow)
    ));
    act(&mut game, FO, action)?;
    let piece = game
        .core
        .panel
        .slot(target)
        .and_then(|s| s.occupant)
        .ok_or(RuleError::Internal("missing Traffic die"))?;
    assert!(piece.traffic_die);
    assert_eq!(piece.value, value);
    assert_eq!(game.core.hands.get(FO).len(), 3);
    assert!(matches!(game.phase, Phase::Placement { active: CPT, .. }));
    assert!(
        !game
            .core
            .abilities
            .available(AbilityId::Synchronisation, FO)
    );
    Ok(())
}

#[test]
fn traffic_die_obeys_values_order_blockers_and_pair_effects() -> Result<(), RuleError> {
    let mut game = with(&[AbilityId::Synchronisation, AbilityId::Control]);
    game.phase = Phase::Window {
        window: Window::Synchronisation { by: CPT, value: 3 },
        waiting: vec![FO],
    };
    let value_error = Action::PlaceTraffic {
        slot: slot(StationKind::Gear, 0),
        focus: 0,
    };
    assert!(matches!(
        act(&mut game, FO, value_error),
        Err(RuleError::ValueNotAllowed { .. })
    ));
    let order_error = Action::PlaceTraffic {
        slot: slot(StationKind::Flaps, 1),
        focus: 0,
    };
    assert!(matches!(
        act(&mut game, FO, order_error),
        Err(RuleError::OutOfOrder(_))
    ));
    let blocked = slot(StationKind::Gear, 1);
    game.core
        .panel
        .slot_mut(blocked)
        .ok_or(RuleError::Internal("missing slot"))?
        .blocked = true;
    assert!(matches!(
        act(
            &mut game,
            FO,
            Action::PlaceTraffic {
                slot: blocked,
                focus: 0
            }
        ),
        Err(RuleError::Blocked(_))
    ));
    game.core
        .panel
        .slot_mut(slot(StationKind::Attitude, 1))
        .ok_or(RuleError::Internal("missing slot"))?
        .occupant = Some(crate::panel::Placed::new(FO, 3));
    act(
        &mut game,
        FO,
        Action::PlaceTraffic {
            slot: slot(StationKind::Attitude, 0),
            focus: 0,
        },
    )?;
    assert_eq!(game.core.panel.pair(StationKind::Attitude), Some((3, 3)));
    assert_eq!(game.core.focus, 1);
    Ok(())
}

#[test]
fn synchronisation_ignores_trainee_tokens_and_reports_no_space() -> Result<(), RuleError> {
    let mut game = with(&[AbilityId::Synchronisation]);
    let mut token = crate::panel::Placed::new(CPT, 1);
    token.trainee_token = true;
    game.core
        .panel
        .slot_mut(slot(StationKind::Gear, 0))
        .ok_or(RuleError::Internal("missing slot"))?
        .occupant = Some(token);
    assert!(put(&mut game, CPT, 0, slot(StationKind::Gear, 1)).is_err());
    put(&mut game, CPT, 1, slot(StationKind::Attitude, 0))?;
    put(&mut game, FO, 0, slot(StationKind::Flaps, 0))?;
    assert!(
        !game
            .core
            .abilities
            .used_this_round
            .contains(&AbilityId::Synchronisation)
    );

    let mut game = with(&[AbilityId::Synchronisation]);
    for target in &mut game.core.panel.slots {
        if target.id != slot(StationKind::Gear, 0) && target.id != slot(StationKind::Flaps, 0) {
            target.blocked = true;
        }
    }
    put(&mut game, CPT, 0, slot(StationKind::Gear, 0))?;
    let events = put(&mut game, FO, 0, slot(StationKind::Flaps, 0))?;
    assert!(
        events
            .iter()
            .any(|e| e.event == Event::SynchronisationDiscarded)
    );
    assert!(!matches!(game.phase, Phase::Window { .. }));
    Ok(())
}

#[test]
fn working_together_can_interrupt_reroll_and_restores_its_progress() -> Result<(), RuleError> {
    let mut game = with(&[AbilityId::WorkingTogether, AbilityId::Adaptation]);
    game.phase = Phase::Reroll {
        next: CPT,
        done: vec![CPT],
    };
    assert!(
        matches!(game.status(), Status::Awaiting(ref seats) if seats.contains(&CPT) && seats.contains(&FO))
    );
    act(
        &mut game,
        CPT,
        Action::UseAbility(AbilityUse::WorkingTogether { die: DieId(0) }),
    )?;
    act(&mut game, FO, Action::ExchangeDie { die: DieId(0) })?;
    assert_eq!(
        game.phase,
        Phase::Reroll {
            next: CPT,
            done: vec![CPT]
        }
    );
    act(
        &mut game,
        CPT,
        Action::UseAbility(AbilityUse::Adaptation { die: DieId(1) }),
    )?;
    assert_eq!(
        game.phase,
        Phase::Reroll {
            next: CPT,
            done: vec![CPT]
        }
    );
    Ok(())
}

#[test]
fn traffic_die_does_not_consume_a_pilot_die_or_reserve() -> Result<(), RuleError> {
    let mut game = with(&[AbilityId::Synchronisation]);
    game.core.modules.engine_out = true;
    *game.core.reserve.get_mut(FO) = 2;
    game.core.hands.get_mut(FO).truncate(2);
    game.phase = Phase::Window {
        window: Window::Synchronisation { by: CPT, value: 3 },
        waiting: vec![FO],
    };
    let before = game.core.hands.get(FO).clone();
    act(
        &mut game,
        FO,
        Action::PlaceTraffic {
            slot: slot(StationKind::Focus, 0),
            focus: 0,
        },
    )?;
    assert_eq!(*game.core.hands.get(FO), before);
    assert_eq!(*game.core.reserve.get(FO), 2);
    assert_eq!(game.core.placements_left(FO), 3);
    Ok(())
}

#[test]
fn swap_interrupts_synchronisation_without_changing_its_roll() -> Result<(), RuleError> {
    let mut game = with(&[AbilityId::Synchronisation, AbilityId::WorkingTogether]);
    game.phase = Phase::Window {
        window: Window::Synchronisation { by: CPT, value: 4 },
        waiting: vec![FO],
    };
    act(
        &mut game,
        CPT,
        Action::UseAbility(AbilityUse::WorkingTogether { die: DieId(0) }),
    )?;
    act(&mut game, FO, Action::ExchangeDie { die: DieId(0) })?;
    assert_eq!(
        game.phase,
        Phase::Window {
            window: Window::Synchronisation { by: CPT, value: 4 },
            waiting: vec![FO],
        }
    );
    Ok(())
}

#[test]
fn synchronisation_with_weather_and_engine_out_keeps_the_extra_die_separate()
-> Result<(), RuleError> {
    let mut scenario = crate::testing::scenario(clear(3), 3);
    scenario.modules.push(crate::data::ModuleTag::EngineOut);
    scenario
        .descent
        .steps
        .first_mut()
        .ok_or(RuleError::Internal("missing altitude step"))?
        .weather = vec![
        crate::flight::Weather::LowVisibility,
        crate::flight::Weather::Turbulence,
    ];
    let mut state = crate::state::Core::new(&scenario)?;
    state.abilities.in_play.push(AbilityId::Synchronisation);
    let mut game = placing(state, &[1, 3], &[2, 3]);
    *game.core.reserve.get_mut(CPT) = 2;
    *game.core.reserve.get_mut(FO) = 2;
    put(&mut game, CPT, 0, slot(StationKind::Gear, 0))?;
    put(&mut game, FO, 0, slot(StationKind::Flaps, 0))?;
    let before = game.core.hands.get(FO).clone();
    let reserve = *game.core.reserve.get(FO);
    act(
        &mut game,
        FO,
        Action::PlaceTraffic {
            slot: slot(StationKind::Focus, 0),
            focus: 0,
        },
    )?;
    assert_eq!(*game.core.hands.get(FO), before);
    assert_eq!(*game.core.reserve.get(FO), reserve);
    assert_eq!(game.core.placements_left(FO), 2);
    Ok(())
}

#[test]
fn stuck_gear_never_triggers_synchronisation() -> Result<(), RuleError> {
    let mut scenario = crate::testing::scenario(clear(4), 4);
    scenario.modules.push(crate::data::ModuleTag::StuckGear);
    let mut state = crate::state::Core::new(&scenario)?;
    state.abilities.in_play.push(AbilityId::Synchronisation);
    let mut game = placing(state, &[1, 3, 3, 4], &[2, 3, 3, 5]);
    assert!(matches!(
        put(&mut game, CPT, 0, slot(StationKind::Gear, 0)),
        Err(RuleError::Blocked(_))
    ));
    put(&mut game, CPT, 1, slot(StationKind::Attitude, 0))?;
    put(&mut game, FO, 0, slot(StationKind::Flaps, 0))?;
    assert!(matches!(game.phase, Phase::Placement { .. }));
    assert!(
        game.core
            .abilities
            .available(AbilityId::Synchronisation, FO)
    );
    Ok(())
}

#[test]
fn timer_continues_during_ability_windows() -> Result<(), RuleError> {
    use rand::SeedableRng;
    use std::time::Duration;
    use tabletop_core::{Ctx, GameRng};

    let mut game = with(&[AbilityId::Synchronisation, AbilityId::WorkingTogether]);
    game.core.modules.timer = Some(Duration::from_secs(10));
    let deadline = game
        .deadline()
        .ok_or(RuleError::Internal("missing deadline"))?;
    put(&mut game, CPT, 0, slot(StationKind::Gear, 0))?;
    put(&mut game, FO, 0, slot(StationKind::Flaps, 0))?;
    assert_eq!(game.deadline(), Some(deadline));
    act(
        &mut game,
        CPT,
        Action::UseAbility(AbilityUse::WorkingTogether { die: DieId(1) }),
    )?;
    assert_eq!(game.deadline(), Some(deadline));
    let mut rng = GameRng::seed_from_u64(1);
    let events = game.on_timeout(&mut Ctx {
        rng: &mut rng,
        now: deadline,
    });
    assert!(events.iter().any(|e| e.event == Event::TimeUp));
    assert!(matches!(game.phase, Phase::Finished(_)));
    Ok(())
}

#[test]
fn synchronisation_and_exchange_replay_and_undo()
-> Result<(), tabletop_core::EngineError<RuleError>> {
    use std::time::Duration;
    use tabletop_core::{Engine, EngineError};
    let missing = |message| EngineError::Rules(RuleError::Internal(message));
    let mut scenario = crate::testing::scenario(clear(4), 4);
    scenario.abilities = 2;
    scenario.chosen = vec![AbilityId::Synchronisation, AbilityId::WorkingTogether];
    for seed in 0..100 {
        let (mut engine, _) =
            Engine::<crate::GlidePath>::new(scenario.clone(), seed).map_err(EngineError::Rules)?;
        engine.submit(CPT, Action::Ready, Duration::ZERO)?;
        engine.submit(FO, Action::Ready, Duration::ZERO)?;
        let cpt = engine
            .view(CPT)
            .hand
            .iter()
            .find(|die| die.value <= 2)
            .map(|die| die.id);
        let fo = engine
            .view(FO)
            .hand
            .iter()
            .find(|die| die.value <= 2)
            .map(|die| die.id);
        let (Some(cpt), Some(fo)) = (cpt, fo) else {
            continue;
        };
        engine.submit(
            CPT,
            Action::PlaceDie {
                die: cpt,
                slot: slot(StationKind::Gear, 0),
                focus: 0,
            },
            Duration::ZERO,
        )?;
        let trigger = Action::PlaceDie {
            die: fo,
            slot: slot(StationKind::Flaps, 0),
            focus: 0,
        };
        assert_eq!(engine.state().reversal(FO, &trigger), Reversal::Never);
        engine.submit(FO, trigger, Duration::ZERO)?;
        let offered = engine
            .view(CPT)
            .hand
            .first()
            .ok_or(missing("no offered die"))?
            .id;
        engine.submit(
            CPT,
            Action::UseAbility(AbilityUse::WorkingTogether { die: offered }),
            Duration::ZERO,
        )?;
        let before = (engine.view(CPT), engine.view(FO));
        let response = before.1.hand.first().ok_or(missing("no response die"))?.id;
        engine.submit(FO, Action::ExchangeDie { die: response }, Duration::ZERO)?;
        let replayed = engine.replay().run()?;
        assert_eq!(
            (replayed.view(CPT), replayed.view(FO)),
            (engine.view(CPT), engine.view(FO))
        );
        let keep = engine
            .undo_point(&[FO])
            .map_err(|_| missing("exchange could not be undone"))?;
        let (rewound, _) = engine.rewound(keep)?;
        assert_eq!((rewound.view(CPT), rewound.view(FO)), before);
        return Ok(());
    }
    Err(missing("no suitable seed"))
}
