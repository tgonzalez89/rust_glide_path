//! Glide Path against the generic conformance checks, plus checks of hidden information and
//! fixed-seed games for every bundled scenario.

use std::cell::RefCell;
use std::time::Duration;

use glide_path_rules::{
    Action, Catalogue, CockpitView, GlidePath, Outcome, Scenario, Seat, StationKind,
};
use rand::{RngExt, SeedableRng};
use tabletop_core::choice::{ActionTree, Choice};
use tabletop_core::{Ctx, Engine, Game, GameRng, Status};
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
            let leaked = events
                .iter()
                .any(|e| e.audience.includes(&watcher) && e.event.reveals_hand() == Some(partner));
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
            // Also the first option at every level: a fixed way to play.
            play(&scenario, seed, first_action)?;
        }
    }
    Ok(())
}

/// A careful test pilot: never takes an action that loses at once (trying it on a copy of
/// the game), fills its own Attitude and Thrust slots first, and otherwise picks at random.
fn careful(game: &GlidePath, seat: Seat, rng: &mut GameRng) -> Option<Action> {
    let view = game.view(seat);
    let actions = walked::<GlidePath>(&view);
    let survives = |action: &Action| {
        let mut copy = game.clone();
        let mut sim = GameRng::seed_from_u64(0);
        let mut ctx = Ctx {
            rng: &mut sim,
            now: Duration::ZERO,
        };
        copy.apply(seat, action.clone(), &mut ctx).is_ok()
            && !matches!(copy.status(), Status::Finished(Outcome::Lost(_)))
    };
    let controls = |action: &Action| match action {
        Action::PlaceDie { slot, .. }
        | Action::Train {
            token_slot: slot, ..
        } => {
            matches!(slot.station, StationKind::Attitude | StationKind::Thrust)
        }
        _ => false,
    };
    let safe: Vec<Action> = actions.iter().filter(|a| survives(a)).cloned().collect();
    let urgent: Vec<Action> = safe.iter().filter(|a| controls(a)).cloned().collect();
    let pool = [urgent, safe, actions]
        .into_iter()
        .find(|pool| !pool.is_empty())?;
    pool.get(rng.random_range(0..pool.len())).cloned()
}

// One careful game per scenario: how it ends and the round it reached.
const EXPECTED_GAMES: &[(&str, &str)] = &[
    ("S00", "Lost: landed short of the runway (round 6)"),
    ("S01", "Lost: Attitude or Thrust was left empty (round 2)"),
    ("S02", "Lost: Attitude or Thrust was left empty (round 3)"),
    ("S03", "Lost: out of fuel (round 5)"),
    ("S04", "Lost: Attitude or Thrust was left empty (round 2)"),
    ("S05", "Lost: Attitude or Thrust was left empty (round 4)"),
    ("S06", "Lost: landed short of the runway (round 6)"),
    ("S07", "Lost: out of fuel (round 5)"),
    ("S08", "Lost: landed short of the runway (round 6)"),
    ("S09", "Lost: Attitude or Thrust was left empty (round 2)"),
    ("S10", "Lost: Attitude or Thrust was left empty (round 2)"),
    (
        "S11",
        "Lost: off course (tilt outside the heading window) (round 4)",
    ),
    ("S12", "Lost: Attitude or Thrust was left empty (round 3)"),
    ("S13", "Lost: out of fuel (round 6)"),
    ("S14", "Lost: Attitude or Thrust was left empty (round 4)"),
    ("ART-S1-01", "Lost: landed short of the runway (round 6)"),
    (
        "ART-S1-02",
        "Lost: Attitude or Thrust was left empty (round 3)",
    ),
    (
        "ART-S1-03",
        "Lost: Attitude or Thrust was left empty (round 3)",
    ),
    (
        "ART-S1-04",
        "Lost: Attitude or Thrust was left empty (round 2)",
    ),
    (
        "ART-S1-05",
        "Lost: Attitude or Thrust was left empty (round 3)",
    ),
    (
        "ART-S1-06",
        "Lost: Attitude or Thrust was left empty (round 3)",
    ),
    (
        "ART-S1-07",
        "Lost: Attitude or Thrust was left empty (round 1)",
    ),
    (
        "ART-S1-08",
        "Lost: Attitude or Thrust was left empty (round 4)",
    ),
    ("ART-S1-09", "Lost: landed short of the runway (round 6)"),
    (
        "ART-S1-10",
        "Lost: Attitude or Thrust was left empty (round 6)",
    ),
    (
        "ART-S1-11",
        "Lost: Attitude or Thrust was left empty (round 6)",
    ),
    (
        "ART-S1-12",
        "Lost: Attitude or Thrust was left empty (round 1)",
    ),
    ("ART-S1-13", "Lost: landed short of the runway (round 6)"),
    (
        "ART-S1-14",
        "Lost: Attitude or Thrust was left empty (round 3)",
    ),
    (
        "ART-S1-15",
        "Lost: off course (tilt outside the heading window) (round 1)",
    ),
    ("ART-S1-16", "Lost: out of fuel (round 5)"),
    (
        "ART-S1-17",
        "Lost: Attitude or Thrust was left empty (round 3)",
    ),
    (
        "ART-S1-18",
        "Lost: Attitude or Thrust was left empty (round 2)",
    ),
    (
        "ART-S1-19",
        "Lost: Attitude or Thrust was left empty (round 4)",
    ),
    (
        "ART-S1-20",
        "Lost: Attitude or Thrust was left empty (round 1)",
    ),
    (
        "ART-S1-21",
        "Lost: Attitude or Thrust was left empty (round 3)",
    ),
    ("ART-S2-01", "Lost: landed short of the runway (round 6)"),
    (
        "ART-S2-02",
        "Lost: Attitude or Thrust was left empty (round 2)",
    ),
    (
        "ART-S2-03",
        "Lost: Attitude or Thrust was left empty (round 2)",
    ),
    (
        "ART-S2-04",
        "Lost: Attitude or Thrust was left empty (round 2)",
    ),
    (
        "ART-S2-05",
        "Lost: Attitude or Thrust was left empty (round 1)",
    ),
    (
        "ART-S2-06",
        "Lost: Attitude or Thrust was left empty (round 3)",
    ),
    (
        "ART-S2-07",
        "Lost: Attitude or Thrust was left empty (round 1)",
    ),
    (
        "ART-S2-08",
        "Lost: Attitude or Thrust was left empty (round 3)",
    ),
    (
        "ART-S2-09",
        "Lost: Attitude or Thrust was left empty (round 3)",
    ),
    (
        "ART-S2-10",
        "Lost: Attitude or Thrust was left empty (round 3)",
    ),
    (
        "ART-S2-11",
        "Lost: Attitude or Thrust was left empty (round 2)",
    ),
    (
        "ART-S2-12",
        "Lost: Attitude or Thrust was left empty (round 3)",
    ),
    ("ART-S2-13", "Lost: landed short of the runway (round 6)"),
    (
        "ART-S2-14",
        "Lost: Attitude or Thrust was left empty (round 4)",
    ),
    ("ART-S2-15", "Lost: landed short of the runway (round 6)"),
    ("ART-S2-16", "Lost: landed short of the runway (round 6)"),
    (
        "ART-S2-17",
        "Lost: off course (tilt outside the heading window) (round 2)",
    ),
    (
        "ART-S2-18",
        "Lost: off course (tilt outside the heading window) (round 2)",
    ),
    ("ART-S2-19", "Lost: out of fuel (round 5)"),
    (
        "ART-S2-20",
        "Lost: Attitude or Thrust was left empty (round 3)",
    ),
    (
        "ART-S3-01",
        "Lost: Attitude or Thrust was left empty (round 3)",
    ),
    ("ART-S3-02", "Lost: landed short of the runway (round 6)"),
    ("ART-S3-03", "Lost: collision with traffic (round 1)"),
    (
        "ART-S3-04",
        "Lost: Attitude or Thrust was left empty (round 3)",
    ),
    (
        "ART-S3-05",
        "Lost: Attitude or Thrust was left empty (round 3)",
    ),
    (
        "ART-S3-06",
        "Lost: Attitude or Thrust was left empty (round 4)",
    ),
    (
        "ART-S3-07",
        "Lost: off course (tilt outside the heading window) (round 1)",
    ),
    (
        "ART-S3-08",
        "Lost: off course (tilt outside the heading window) (round 5)",
    ),
    (
        "ART-S3-09",
        "Lost: Attitude or Thrust was left empty (round 3)",
    ),
    ("ART-S3-10", "Lost: collision with traffic (round 3)"),
    ("ART-S3-11", "Lost: collision with traffic (round 5)"),
    (
        "ART-S3-12",
        "Lost: Attitude or Thrust was left empty (round 5)",
    ),
    (
        "ART-S3-13",
        "Lost: off course (tilt outside the heading window) (round 1)",
    ),
    (
        "ART-S3-14",
        "Lost: Attitude or Thrust was left empty (round 3)",
    ),
];

#[test]
fn golden_games_end_the_same_way() -> Result<(), Failure> {
    // A changed result needs a rules-version review before updating the expected list.
    let expected = EXPECTED_GAMES;
    let mut actual = Vec::new();
    for scenario in scenarios()? {
        let fail = |why: String| Failure(format!("{}: {why}", scenario.id));
        let (mut engine, _) =
            Engine::<GlidePath>::new(scenario.clone(), 7).map_err(|e| fail(e.to_string()))?;
        let mut rng = GameRng::seed_from_u64(7);
        let mut steps = 0;
        while let Status::Awaiting(seats) = engine.status() {
            let seat = *seats
                .first()
                .ok_or_else(|| fail("nobody awaited".to_owned()))?;
            let action = careful(engine.state(), seat, &mut rng)
                .ok_or_else(|| fail(format!("{seat} has no action")))?;
            engine
                .submit(seat, action, Duration::ZERO)
                .map_err(|e| fail(e.to_string()))?;
            steps += 1;
            if steps > 1000 {
                return Err(fail("the game did not end".to_owned()));
            }
        }
        let replayed = engine.replay().run().map_err(|e| fail(e.to_string()))?;
        assert_eq!(replayed.status(), engine.status(), "{}", scenario.id);
        let round = engine.view(Seat::Captain).round;
        let Status::Finished(outcome) = engine.status() else {
            return Err(fail("not finished".to_owned()));
        };
        actual.push((scenario.id.clone(), format!("{outcome} (round {round})")));
    }
    let matches = actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|((id, text), (want_id, want))| id == want_id && text == want);
    let listing: Vec<String> = actual
        .iter()
        .map(|(id, text)| format!("        (\"{id}\", \"{text}\"),"))
        .collect();
    assert!(
        matches,
        "golden games changed. If the rules change was intended, bump RULES_VERSION and \
         NETWORK_ID (old saves would replay differently), then update the list:\n{}",
        listing.join("\n")
    );
    Ok(())
}
