//! Tunes the Steady pilot's weights for a group of scenarios by coordinate search, then checks
//! the result on seeds it was not tuned on.
//!
//! `cargo run --release -p glide-path-ai --example tune -- <icy|fuel|default> [games] [passes]`
//!
//! Each weight in turn is tried at a few multiples of its value; a change is kept when it scores
//! better over `games` seeds of every scenario in the group. The score gives partial credit
//! (rungs completed, how far the game got) so that rare landings still leave a trail to follow.

use std::thread;
use std::time::Duration;

use glide_path_ai::{Heuristic, Weights};
use glide_path_rules::{Catalogue, GlidePath, Outcome, Scenario, Seat};
use tabletop_core::{Engine, Status};
use tabletop_session::{SeatStatus, Strategy};

/// How one game went.
#[derive(Debug, Default, Clone, Copy)]
struct Result {
    landed: u32,
    fitness: i64,
}

/// Plays one game with `weights` in both seats.
fn play(scenario: &Scenario, seed: u64, weights: Weights) -> Result {
    let Ok((mut engine, _)) = Engine::<GlidePath>::new(scenario.clone(), seed) else {
        return Result::default();
    };
    let mut pilots = [
        Heuristic::with_weights(seed, weights),
        Heuristic::with_weights(seed.wrapping_add(1000), weights),
    ];
    for _ in 0..3000 {
        let seats = match engine.status() {
            Status::Awaiting(seats) => seats,
            Status::Finished(outcome) => {
                let view = engine.view(Seat::Captain);
                let rungs = view
                    .modules
                    .icy
                    .as_ref()
                    .map_or(0, |icy| i64::try_from(icy.completed).unwrap_or(0));
                let (landed, fitness) = match outcome {
                    Outcome::Landed => (1, 400),
                    Outcome::RoughLanding(failures) => {
                        (0, 40 - 8 * i64::try_from(failures.len()).unwrap_or(5))
                    }
                    Outcome::Lost(_) => (0, 3 * i64::from(view.round)),
                };
                return Result {
                    landed,
                    fitness: fitness + 5 * rungs,
                };
            }
        };
        let Some(seat) = seats.first().copied() else {
            break;
        };
        let status = SeatStatus::new(seat, engine.status(), engine.deadline());
        let Some(pilot) = pilots.get_mut(usize::from(seat != Seat::Captain)) else {
            break;
        };
        let Some(action) = pilot.choose(&engine.view(seat), &status) else {
            break;
        };
        if engine.submit(seat, action, Duration::ZERO).is_err() {
            break;
        }
    }
    Result::default()
}

/// Plays every scenario over seeds `first..first + games`, spread over the machine's cores.
fn evaluate(scenarios: &[Scenario], first: u64, games: u64, weights: Weights) -> Result {
    let jobs: Vec<(usize, u64)> = (0..scenarios.len())
        .flat_map(|s| (first..first + games).map(move |seed| (s, seed)))
        .collect();
    let workers = thread::available_parallelism().map_or(4, usize::from);
    let chunk = jobs.len().div_ceil(workers).max(1);
    thread::scope(|scope| {
        let handles: Vec<_> = jobs
            .chunks(chunk)
            .map(|part| {
                scope.spawn(move || {
                    part.iter().fold(Result::default(), |total, (s, seed)| {
                        let one = scenarios
                            .get(*s)
                            .map_or_else(Result::default, |sc| play(sc, *seed, weights));
                        Result {
                            landed: total.landed + one.landed,
                            fitness: total.fitness + one.fitness,
                        }
                    })
                })
            })
            .collect();
        handles
            .into_iter()
            .filter_map(|h| h.join().ok())
            .fold(Result::default(), |total, one| Result {
                landed: total.landed + one.landed,
                fitness: total.fitness + one.fitness,
            })
    })
}

/// Values to try instead of `value`.
fn candidates(value: i32) -> Vec<i32> {
    let mut tries = if value == 0 {
        vec![10, 25, 50, 100]
    } else {
        vec![
            value / 2,
            value * 3 / 4,
            value * 5 / 4,
            value * 3 / 2,
            value * 2,
        ]
    };
    tries.retain(|v| *v != value);
    tries.dedup();
    tries
}

fn main() -> std::result::Result<(), String> {
    let mut args = std::env::args().skip(1);
    let group = args.next().unwrap_or_else(|| "icy".to_owned());
    let games: u64 = args.next().and_then(|a| a.parse().ok()).unwrap_or(200);
    let passes: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(2);
    let (ids, start): (&[&str], Weights) = match group.as_str() {
        "icy" => (&["S08", "S11", "S14"], Weights::ICY),
        "fuel" => (&["S03", "S07", "S09", "S13"], Weights::FUEL),
        "default" => (
            &["S01", "S02", "S04", "S05", "S06", "S10", "S12"],
            Weights::DEFAULT,
        ),
        other => return Err(format!("unknown group {other}: use icy, fuel or default")),
    };
    let catalogue = Catalogue::bundled().map_err(|e| e.to_string())?;
    let scenarios = ids
        .iter()
        .map(|id| catalogue.scenario(id).map_err(|e| e.to_string()))
        .collect::<std::result::Result<Vec<_>, _>>()?;

    let mut best = start;
    let mut score = evaluate(&scenarios, 0, games, best);
    println!("start: landed {} fitness {}", score.landed, score.fitness);
    for pass in 1..=passes {
        for index in 0..best.named_mut().len() {
            let mut trial = best;
            let Some((name, value)) = trial.named_mut().into_iter().nth(index) else {
                continue;
            };
            let current = *value;
            for candidate in candidates(current) {
                let mut changed = best;
                if let Some((_, slot)) = changed.named_mut().into_iter().nth(index) {
                    *slot = candidate;
                }
                let result = evaluate(&scenarios, 0, games, changed);
                if result.fitness > score.fitness {
                    println!(
                        "pass {pass}: {name} {current} -> {candidate}: landed {} fitness {}",
                        result.landed, result.fitness
                    );
                    best = changed;
                    score = result;
                }
            }
        }
    }
    // Seeds the search never saw.
    let unseen = 1_000_000;
    let before = evaluate(&scenarios, unseen, games, start);
    let after = evaluate(&scenarios, unseen, games, best);
    println!(
        "unseen seeds: start landed {} fitness {}, tuned landed {} fitness {}",
        before.landed, before.fitness, after.landed, after.fitness
    );
    println!("tuned: {best:#?}");
    Ok(())
}
