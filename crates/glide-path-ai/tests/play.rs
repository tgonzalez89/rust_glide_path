//! Computer pilots play whole games without being rejected.

use glide_path_ai::{ais, default_ai, play};
use glide_path_rules::{Catalogue, SeatMap};

#[test]
fn every_ai_finishes_every_scenario() -> Result<(), String> {
    let catalogue = Catalogue::bundled().map_err(|e| e.to_string())?;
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
