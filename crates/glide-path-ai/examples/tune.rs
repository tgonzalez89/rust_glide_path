//! Tunes the Steady pilot's weights for a group of scenarios by coordinate search, then checks
//! the result on seeds it was not tuned on.
//!
//! `cargo run --release -p glide-path-ai --example tune -- <icy|fuel|default> [games] [passes]`
//!
//! Each weight in turn is tried at a few multiples of its value; a change is kept when it scores
//! better over `games` seeds of every scenario in the group. The score gives partial credit
//! (rungs completed, how far the game got) so that rare landings still leave a trail to follow.

use std::ops::Add;

use glide_path_ai::{Heuristic, Weights, in_parallel, play};
use glide_path_rules::{Catalogue, Outcome, Scenario, Seat, SeatMap};

/// How a game, or a batch of games, went.
#[derive(Debug, Default, Clone, Copy)]
struct Score {
    landed: u32,
    fitness: i64,
}

impl Add for Score {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self {
            landed: self.landed + other.landed,
            fitness: self.fitness + other.fitness,
        }
    }
}

/// Plays one game with `weights` in both seats.
fn score(scenario: &Scenario, seed: u64, weights: Weights) -> Result<Score, String> {
    let mut pilots = SeatMap {
        captain: Heuristic::with_weights(seed, weights),
        first_officer: Heuristic::with_weights(seed.wrapping_add(1000), weights),
    };
    let engine = play(scenario, seed, &mut pilots)
        .map_err(|error| format!("scenario {} seed {seed}: {error}", scenario.id))?;
    let view = engine.view(Seat::Captain);
    let rungs = view
        .modules
        .icy
        .as_ref()
        .map_or(0, |icy| i64::try_from(icy.completed).unwrap_or(0));
    let (landed, fitness) = match view.outcome() {
        Some(Outcome::Landed) => (1, 400),
        Some(Outcome::RoughLanding(failures)) => {
            (0, 40 - 8 * i64::try_from(failures.len()).unwrap_or(5))
        }
        Some(Outcome::Lost(_)) => (0, 3 * i64::from(view.round)),
        None => {
            return Err(format!(
                "scenario {} seed {seed}: game finished without an outcome",
                scenario.id
            ));
        }
    };
    Ok(Score {
        landed,
        fitness: fitness + 5 * rungs,
    })
}

/// Plays every scenario over seeds `first..first + games`, spread over the machine's cores.
fn evaluate(
    scenarios: &[Scenario],
    first: u64,
    games: u64,
    weights: Weights,
) -> Result<Score, String> {
    let jobs: Vec<(&Scenario, u64)> = scenarios
        .iter()
        .flat_map(|scenario| (first..first + games).map(move |seed| (scenario, seed)))
        .collect();
    in_parallel(&jobs, |(scenario, seed)| score(scenario, *seed, weights))?
        .into_iter()
        .try_fold(Score::default(), |total, score| {
            score.map(|score| total + score)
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

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let group = args.next().unwrap_or_else(|| "icy".to_owned());
    let games: u64 = args.next().and_then(|a| a.parse().ok()).unwrap_or(200);
    let passes: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(2);
    let (ids, start): (&[&str], Weights) = match group.as_str() {
        "icy" => (&["S08", "S11", "S14"], Weights::ICY),
        "fuel" => (&["S03", "S07", "S09", "S13"], Weights::FUEL),
        "default" => (
            &["S00", "S01", "S02", "S04", "S05", "S06", "S10", "S12"],
            Weights::DEFAULT,
        ),
        other => return Err(format!("unknown group {other}: use icy, fuel or default")),
    };
    let catalogue = Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
        .map_err(|e| e.to_string())?;
    let scenarios = ids
        .iter()
        .map(|id| catalogue.scenario(id).map_err(|e| e.to_string()))
        .collect::<Result<Vec<_>, _>>()?;

    let mut best = start;
    let mut score = evaluate(&scenarios, 0, games, best)?;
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
                let result = evaluate(&scenarios, 0, games, changed)?;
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
    let before = evaluate(&scenarios, unseen, games, start)?;
    let after = evaluate(&scenarios, unseen, games, best)?;
    println!(
        "unseen seeds: start landed {} fitness {}, tuned landed {} fitness {}",
        before.landed, before.fitness, after.landed, after.fitness
    );
    println!("tuned: {best:#?}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use glide_path_rules::ModuleTag;

    #[test]
    fn evaluation_reports_a_failed_game() -> Result<(), String> {
        let catalogue =
            Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
                .map_err(|error| error.to_string())?;
        let mut invalid = catalogue
            .scenario("S00")
            .map_err(|error| error.to_string())?;
        invalid.modules = vec![ModuleTag::Fuel, ModuleTag::FuelLeak];
        let error = evaluate(&[invalid], 0, 1, Weights::DEFAULT)
            .expect_err("invalid scenario should fail evaluation");
        assert!(error.contains("scenario S00 seed 0"), "{error}");
        Ok(())
    }
}
