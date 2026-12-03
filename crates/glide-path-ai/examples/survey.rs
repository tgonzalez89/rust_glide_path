//! Plays the Steady pilot in both seats on the bundled scenarios and tallies how the games end.
//!
//! `cargo run --release -p glide-path-ai --example survey -- [games] [scenario...]`

use std::collections::BTreeMap;
use std::time::Duration;

use glide_path_ai::Heuristic;
use glide_path_rules::{Catalogue, GlidePath, Outcome, Scenario, Seat};
use tabletop_core::{Engine, Status};
use tabletop_session::{SeatStatus, Strategy};

/// Plays one game; returns its outcome and last round.
fn play(scenario: &Scenario, seed: u64) -> Result<(Outcome, u16), String> {
    let (mut engine, _) =
        Engine::<GlidePath>::new(scenario.clone(), seed).map_err(|e| e.to_string())?;
    let mut pilots = [
        Heuristic::new(seed),
        Heuristic::new(seed.wrapping_add(1000)),
    ];
    for _ in 0..3000 {
        let seats = match engine.status() {
            Status::Awaiting(seats) => seats,
            Status::Finished(outcome) => return Ok((outcome, engine.view(Seat::Captain).round)),
        };
        let seat = *seats.first().ok_or("nobody awaited")?;
        let status = SeatStatus::new(seat, engine.status(), engine.deadline());
        let pilot = pilots
            .get_mut(usize::from(seat != Seat::Captain))
            .ok_or("no pilot")?;
        let action = pilot
            .choose(&engine.view(seat), &status)
            .ok_or("no action")?;
        engine
            .submit(seat, action, Duration::ZERO)
            .map_err(|e| e.to_string())?;
    }
    Err("the game did not end".to_owned())
}

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let games: u64 = args.next().and_then(|a| a.parse().ok()).unwrap_or(30);
    let only: Vec<String> = args.collect();
    let catalogue = Catalogue::bundled().map_err(|e| e.to_string())?;
    let mut total = 0;
    for info in catalogue.scenarios() {
        if !only.is_empty() && !only.contains(&info.id) {
            continue;
        }
        let scenario = catalogue.scenario(&info.id).map_err(|e| e.to_string())?;
        let mut tally: BTreeMap<String, u32> = BTreeMap::new();
        let mut landed = 0;
        for seed in 0..games {
            let (outcome, round) = play(&scenario, seed)?;
            landed += u32::from(outcome.is_win());
            let key = match outcome {
                Outcome::Landed => "landed".to_owned(),
                Outcome::Lost(reason) => format!("{reason:?} r{round}"),
                Outcome::RoughLanding(failures) => format!("{failures:?}"),
            };
            *tally.entry(key).or_default() += 1;
        }
        total += landed;
        println!("{} landed {landed}/{games}: {tally:?}", info.id);
    }
    println!("total landed {total}");
    Ok(())
}
