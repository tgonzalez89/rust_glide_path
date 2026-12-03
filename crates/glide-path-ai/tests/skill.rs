//! The Steady pilot flies much better than the Random one, over fixed seeds.

use std::time::Duration;

use glide_path_ai::{Heuristic, ais, default_ai};
use glide_path_rules::{Catalogue, GlidePath, Outcome, Scenario, Seat};
use tabletop_core::{Engine, Status};
use tabletop_session::{RandomStrategy, SeatStatus, Strategy};

/// Makes a pilot for a seed.
type Make = fn(u64) -> Box<dyn Strategy<GlidePath>>;

/// How a batch of games went.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Record {
    landed: u32,
    rounds: u32,
}

/// Play `games` games of `scenario` with pilots from `make` in both seats.
fn fly(make: Make, scenario: &Scenario, games: u64) -> Result<Record, String> {
    let mut record = Record::default();
    for seed in 0..games {
        let (mut engine, _) =
            Engine::<GlidePath>::new(scenario.clone(), seed).map_err(|e| e.to_string())?;
        let mut pilots = [make(seed), make(seed.wrapping_add(1000))];
        let mut steps = 0;
        while let Status::Awaiting(seats) = engine.status() {
            let seat = *seats.first().ok_or("nobody awaited")?;
            let status = SeatStatus::new(seat, engine.status(), engine.deadline());
            let pilot = pilots
                .get_mut(usize::from(seat != Seat::Captain))
                .ok_or("no pilot")?;
            let action = pilot
                .choose(&engine.view(seat), &status)
                .ok_or_else(|| format!("seed {seed}: no action"))?;
            engine
                .submit(seat, action, Duration::ZERO)
                .map_err(|e| format!("seed {seed}: {e}"))?;
            steps += 1;
            if steps > 2000 {
                return Err("the game did not end".to_owned());
            }
        }
        record.rounds += u32::from(engine.view(Seat::Captain).round);
        if engine.status() == Status::Finished(Outcome::Landed) {
            record.landed += 1;
        }
    }
    Ok(record)
}

#[test]
fn steady_lands_routine_scenarios_far_more_often_than_random() -> Result<(), String> {
    let random: Make = |seed| Box::new(RandomStrategy::new(seed));
    let steady: Make = |seed| Box::new(Heuristic::new(seed));
    let catalogue = Catalogue::bundled().map_err(|e| e.to_string())?;
    for id in ["S01", "S02"] {
        let scenario = catalogue.scenario(id).map_err(|e| e.to_string())?;
        let weak = fly(random, &scenario, 30)?;
        let strong = fly(steady, &scenario, 30)?;
        assert!(
            strong.landed >= 8 && strong.landed >= 4 * weak.landed,
            "{id}: random {weak:?}, steady {strong:?}"
        );
        assert!(strong.rounds > 2 * weak.rounds, "{id}: {weak:?} {strong:?}");
    }
    Ok(())
}

#[test]
fn steady_is_the_default_and_listed_after_random() {
    let ids: Vec<&str> = ais().iter().map(|ai| ai.id).collect();
    assert_eq!(ids, ["random", "steady"]);
    assert_eq!(default_ai().id, "steady");
}
