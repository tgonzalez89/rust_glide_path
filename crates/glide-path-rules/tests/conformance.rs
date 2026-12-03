//! Glide Path against the generic conformance checks, plus checks of hidden information and
//! fixed-seed games for every bundled scenario.

use std::cell::RefCell;
use std::time::Duration;

use glide_path_rules::{
    Action, Catalogue, CockpitView, Event, GlidePath, LossReason, Outcome, Scenario, Seat,
};
use rand::{RngExt, SeedableRng};
use tabletop_core::choice::{ActionTree, Choice};
use tabletop_core::{Engine, GameRng, Status};
use tabletop_net::Encoding;
use tabletop_testkit::{Failure, NetPlan, Plan, network_play, random_play_saved, walked};

fn scenarios() -> Result<Vec<Scenario>, Failure> {
    let catalogue = Catalogue::bundled().map_err(|e| Failure(e.to_string()))?;
    catalogue
        .scenarios()
        .iter()
        .map(|info| {
            catalogue
                .scenario(&info.id)
                .map_err(|e| Failure(e.to_string()))
        })
        .collect()
}

#[test]
fn random_games_follow_the_rules() -> Result<(), Failure> {
    for scenario in scenarios()? {
        let plan = Plan {
            games: 100,
            ..Plan::default()
        };
        let summary = random_play_saved::<GlidePath>(&scenario, walked::<GlidePath>, &plan)?;
        assert!(
            summary.finished == plan.games,
            "{}: {summary:?}",
            scenario.id
        );
        assert!(summary.leaves > 0, "{}: {summary:?}", scenario.id);
    }
    Ok(())
}

#[test]
fn random_network_games_match_the_host() -> Result<(), Failure> {
    let scenario = scenarios()?
        .into_iter()
        .next()
        .ok_or_else(|| Failure("no scenario".to_owned()))?;
    for encoding in [Encoding::Full, Encoding::Patch] {
        let plan = NetPlan {
            encoding,
            games: 2,
            interrupt_percent: 1,
            ..NetPlan::default()
        };
        let summary = network_play::<GlidePath>(&scenario, walked::<GlidePath>, &plan)?;
        assert_eq!(summary.finished, plan.games, "{summary:?}");
    }
    Ok(())
}

/// The first option at every level: a fixed way to play.
fn first_action(view: &CockpitView) -> Option<Action> {
    let mut path = Vec::new();
    loop {
        match view.options(&path).into_iter().next()? {
            Choice::Done(_, action) => return Some(action),
            Choice::More(step) => path.push(step),
        }
    }
}

/// Play `scenario` with `seed` to the end, choosing with `choose`, and check that no pilot
/// ever sees the other's unplaced dice.
fn play(
    scenario: &Scenario,
    seed: u64,
    choose: impl Fn(&CockpitView) -> Option<Action>,
) -> Result<Outcome, Failure> {
    let fail = |why: String| Failure(format!("{} seed {seed}: {why}", scenario.id));
    let (mut engine, _) =
        Engine::<GlidePath>::new(scenario.clone(), seed).map_err(|e| fail(e.to_string()))?;
    for _ in 0..1000 {
        let seats = match engine.status() {
            Status::Finished(outcome) => {
                let replayed = engine.replay().run().map_err(|e| fail(e.to_string()))?;
                if replayed.status() != Status::Finished(outcome.clone()) {
                    return Err(fail("the replay ends differently".to_owned()));
                }
                return Ok(outcome);
            }
            Status::Awaiting(seats) => seats,
        };
        let seat = *seats
            .first()
            .ok_or_else(|| fail("nobody awaited".to_owned()))?;
        let view = engine.view(seat);
        let action = choose(&view).ok_or_else(|| fail(format!("{seat} has no action")))?;
        let events = engine
            .submit(seat, action, Duration::ZERO)
            .map_err(|e| fail(e.to_string()))?;
        for watcher in Seat::ALL {
            let partner = watcher.partner();
            let leaked = events.iter().any(|e| {
                e.audience.includes(&watcher)
                    && matches!(&e.event,
                        Event::DiceRolled { seat, .. } | Event::Rerolled { seat, .. }
                            if *seat == partner)
            });
            if leaked {
                return Err(fail(format!("{watcher} saw {partner}'s dice")));
            }
            let view = engine.view(watcher);
            if view.hand.len() > 4 || view.partner_dice > 4 {
                return Err(fail(format!("{watcher}'s view has too many dice")));
            }
        }
    }
    Err(fail("the game did not end".to_owned()))
}

#[test]
fn nobody_sees_the_partners_dice() -> Result<(), Failure> {
    for scenario in scenarios()? {
        for seed in 0..20 {
            let rng = RefCell::new(GameRng::seed_from_u64(seed));
            play(&scenario, seed, |view| {
                let actions = walked::<GlidePath>(view);
                let pick = rng.borrow_mut().random_range(0..actions.len().max(1));
                actions.get(pick).cloned()
            })?;
        }
    }
    Ok(())
}

#[test]
fn fixed_games_end_the_same_way() -> Result<(), Failure> {
    use LossReason::{Collision, Stall};
    // Always taking the first option. A change here means the rules (or the order of the
    // options) changed: check that it was intended, then update the list.
    let expected = [
        ("S01", [Collision, Stall, Collision]),
        ("S02", [Collision, Collision, Stall]),
    ];
    let scenarios = scenarios()?;
    for (id, outcomes) in expected {
        let scenario = scenarios
            .iter()
            .find(|s| s.id == id)
            .ok_or_else(|| Failure(format!("no scenario {id}")))?;
        for (seed, reason) in (0..).zip(outcomes) {
            assert_eq!(
                play(scenario, seed, first_action)?,
                Outcome::Lost(reason),
                "{id} seed {seed}"
            );
        }
    }
    Ok(())
}
