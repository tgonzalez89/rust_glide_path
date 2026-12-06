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
    let catalogue = Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
        .map_err(|e| Failure(e.to_string()))?;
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
    ("YUL", "Lost: landed short of the runway (round 6)"),
    ("HND-1", "Lost: Attitude or Thrust was left empty (round 3)"),
    ("KUL-1", "Lost: Attitude or Thrust was left empty (round 3)"),
    ("TGU-1", "Lost: Attitude or Thrust was left empty (round 2)"),
    ("KUL-2", "Lost: Attitude or Thrust was left empty (round 3)"),
    ("TGU-2", "Lost: Attitude or Thrust was left empty (round 3)"),
    ("HND-2", "Lost: Attitude or Thrust was left empty (round 1)"),
    ("LGA-1", "Lost: Attitude or Thrust was left empty (round 4)"),
    ("LGA-2", "Lost: landed short of the runway (round 6)"),
    ("DUS-1", "Lost: Attitude or Thrust was left empty (round 6)"),
    ("DUS-2", "Lost: Attitude or Thrust was left empty (round 6)"),
    ("CDG-1", "Lost: Attitude or Thrust was left empty (round 1)"),
    ("CDG-2", "Lost: landed short of the runway (round 6)"),
    ("TER-1", "Lost: Attitude or Thrust was left empty (round 3)"),
    (
        "TER-2",
        "Lost: off course (tilt outside the heading window) (round 1)",
    ),
    ("NZIR-1", "Lost: out of fuel (round 5)"),
    (
        "NZIR-2",
        "Lost: Attitude or Thrust was left empty (round 3)",
    ),
    ("BUD-1", "Lost: Attitude or Thrust was left empty (round 2)"),
    ("BUD-2", "Lost: Attitude or Thrust was left empty (round 4)"),
    ("BLQ-1", "Lost: Attitude or Thrust was left empty (round 1)"),
    ("BLQ-2", "Lost: Attitude or Thrust was left empty (round 3)"),
    ("ATL-1", "Lost: landed short of the runway (round 6)"),
    ("ATL-2", "Lost: Attitude or Thrust was left empty (round 2)"),
    ("GIG-1", "Lost: Attitude or Thrust was left empty (round 2)"),
    ("GIG-2", "Lost: Attitude or Thrust was left empty (round 2)"),
    ("PBH-1", "Lost: Attitude or Thrust was left empty (round 1)"),
    ("PBH-2", "Lost: Attitude or Thrust was left empty (round 3)"),
    ("OSL-1", "Lost: Attitude or Thrust was left empty (round 1)"),
    ("OSL-2", "Lost: Attitude or Thrust was left empty (round 3)"),
    ("KEF-1", "Lost: Attitude or Thrust was left empty (round 3)"),
    ("KEF-2", "Lost: Attitude or Thrust was left empty (round 3)"),
    ("LHR-1", "Lost: Attitude or Thrust was left empty (round 2)"),
    ("LHR-2", "Lost: Attitude or Thrust was left empty (round 3)"),
    ("PRG-1", "Lost: landed short of the runway (round 6)"),
    ("PRG-2", "Lost: Attitude or Thrust was left empty (round 4)"),
    ("DUS-3", "Lost: landed short of the runway (round 6)"),
    ("DUS-4", "Lost: landed short of the runway (round 6)"),
    (
        "TER-3",
        "Lost: off course (tilt outside the heading window) (round 2)",
    ),
    (
        "TER-4",
        "Lost: off course (tilt outside the heading window) (round 2)",
    ),
    ("NZIR-3", "Lost: out of fuel (round 5)"),
    (
        "NZIR-4",
        "Lost: Attitude or Thrust was left empty (round 3)",
    ),
    ("KBP-1", "Lost: Attitude or Thrust was left empty (round 3)"),
    ("KBP-2", "Lost: landed short of the runway (round 6)"),
    ("PEK-1", "Lost: collision with traffic (round 1)"),
    ("PEK-2", "Lost: Attitude or Thrust was left empty (round 3)"),
    ("MAD-1", "Lost: Attitude or Thrust was left empty (round 3)"),
    ("MAD-2", "Lost: Attitude or Thrust was left empty (round 4)"),
    (
        "WAW-1",
        "Lost: off course (tilt outside the heading window) (round 1)",
    ),
    (
        "WAW-2",
        "Lost: off course (tilt outside the heading window) (round 5)",
    ),
    ("SYD-1", "Lost: Attitude or Thrust was left empty (round 3)"),
    ("SYD-2", "Lost: collision with traffic (round 3)"),
    ("SXM-1", "Lost: collision with traffic (round 5)"),
    ("SXM-2", "Lost: Attitude or Thrust was left empty (round 5)"),
    (
        "CPT-1",
        "Lost: off course (tilt outside the heading window) (round 1)",
    ),
    ("CPT-2", "Lost: Attitude or Thrust was left empty (round 3)"),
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
