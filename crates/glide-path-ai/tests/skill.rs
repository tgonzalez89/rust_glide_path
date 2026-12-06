//! The Steady pilot flies much better than the Random one, over fixed seeds.

use glide_path_ai::{Heuristic, ais, default_ai, play};
use glide_path_rules::{Catalogue, GlidePath, Outcome, Scenario, Seat, SeatMap};
use tabletop_session::{RandomStrategy, Strategy};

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
        let mut pilots = SeatMap {
            captain: make(seed),
            first_officer: make(seed.wrapping_add(1000)),
        };
        let engine = play(scenario, seed, &mut pilots).map_err(|e| format!("seed {seed}: {e}"))?;
        let view = engine.view(Seat::Captain);
        record.rounds += u32::from(view.round);
        record.landed += u32::from(view.outcome() == Some(&Outcome::Landed));
    }
    Ok(record)
}

#[test]
fn steady_lands_routine_scenarios_far_more_often_than_random() -> Result<(), String> {
    let random: Make = |seed| Box::new(RandomStrategy::new(seed));
    let steady: Make = |seed| Box::new(Heuristic::new(seed));
    let catalogue = Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
        .map_err(|e| e.to_string())?;
    for id in ["S00", "S02"] {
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
