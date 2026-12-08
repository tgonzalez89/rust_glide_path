//! Plays the Steady pilot in both seats on the bundled scenarios and tallies how the games end.
//!
//! `cargo run --release -p glide-path-ai --example survey -- [games] [scenario...]`
//!
//! Game time stands still, so scenarios with the Timer run untimed.

use std::collections::BTreeMap;

use glide_path_ai::{Heuristic, in_parallel, play};
use glide_path_rules::{Catalogue, ModuleTag, Outcome, Scenario, Seat, SeatMap};

/// How one game ended: the tally key, and whether it landed.
fn fly(scenario: &Scenario, seed: u64) -> Result<(String, bool), String> {
    let mut pilots = SeatMap {
        captain: Heuristic::new(seed),
        first_officer: Heuristic::new(seed.wrapping_add(1000)),
    };
    let engine = play(scenario, seed, &mut pilots)
        .map_err(|e| format!("{} seed {seed}: {e}", scenario.id))?;
    let view = engine.view(Seat::Captain);
    let outcome = view.outcome().cloned().ok_or("the game has no outcome")?;
    let key = match &outcome {
        Outcome::Landed => "landed".to_owned(),
        Outcome::Lost(reason) => format!("{reason:?} r{}", view.round),
        Outcome::RoughLanding(failures) => format!("{failures:?}"),
    };
    Ok((key, outcome.is_win()))
}

fn requested_scenarios(
    catalogue: &Catalogue,
    requested: &[String],
) -> Result<Vec<Scenario>, String> {
    let ids = if requested.is_empty() {
        catalogue
            .scenarios()
            .into_iter()
            .map(|info| info.id)
            .collect()
    } else {
        requested.to_vec()
    };
    ids.iter()
        .map(|id| catalogue.scenario(id).map_err(|error| error.to_string()))
        .collect()
}

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let games: u64 = args.next().and_then(|a| a.parse().ok()).unwrap_or(30);
    let only: Vec<String> = args.collect();
    let catalogue = Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
        .map_err(|e| e.to_string())?;
    let scenarios = requested_scenarios(&catalogue, &only)?;
    let jobs: Vec<(&Scenario, u64)> = scenarios
        .iter()
        .flat_map(|scenario| (0..games).map(move |seed| (scenario, seed)))
        .collect();
    let results = in_parallel(&jobs, |(scenario, seed)| fly(scenario, *seed))?;
    let mut results = results.into_iter();
    let mut total = 0;
    for scenario in &scenarios {
        let mut tally: BTreeMap<String, u32> = BTreeMap::new();
        let mut landed = 0;
        for result in results
            .by_ref()
            .take(usize::try_from(games).unwrap_or(usize::MAX))
        {
            let (key, win) = result?;
            landed += u32::from(win);
            *tally.entry(key).or_default() += 1;
        }
        total += landed;
        let untimed = if scenario.modules.contains(&ModuleTag::Timer) {
            " (Timer: untimed here)"
        } else {
            ""
        };
        println!(
            "{} landed {landed}/{games}{untimed}: {tally:?}",
            scenario.id
        );
    }
    println!("total landed {total}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_scenario_ids_are_reported() -> Result<(), String> {
        let catalogue =
            Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
                .map_err(|error| error.to_string())?;
        assert!(
            requested_scenarios(&catalogue, &["missing".to_owned()])
                .is_err_and(|error| error.contains("missing"))
        );
        Ok(())
    }
}
