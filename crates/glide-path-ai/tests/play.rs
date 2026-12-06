//! Computer pilots play whole games without being rejected.

use glide_path_ai::{Heuristic, ais, default_ai, play};
use glide_path_rules::{Catalogue, SeatMap};

#[test]
fn every_ai_finishes_every_scenario() -> Result<(), String> {
    let catalogue = Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
        .map_err(|e| e.to_string())?;
    for ai in ais() {
        for info in catalogue.scenarios() {
            let scenario = catalogue.scenario(&info.id).map_err(|e| e.to_string())?;
            for seed in 0..10 {
                let mut pilots = SeatMap {
                    captain: (ai.make)(),
                    first_officer: (ai.make)(),
                };
                play(&scenario, seed, &mut pilots)
                    .map_err(|e| format!("{} {} seed {seed}: {e}", ai.name, info.id))?;
            }
        }
    }
    assert_eq!(default_ai().id, "steady");
    Ok(())
}

#[test]
fn exchanging_the_last_placeable_die_does_not_stall_the_game() -> Result<(), String> {
    let catalogue = Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
        .map_err(|error| error.to_string())?;
    let scenario = catalogue
        .scenario("KBP-1")
        .map_err(|error| error.to_string())?;
    let mut pilots = SeatMap {
        captain: Heuristic::new(31),
        first_officer: Heuristic::new(10031),
    };
    play(&scenario, 3, &mut pilots)?;
    Ok(())
}
