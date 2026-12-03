//! Computer pilots play whole games without being rejected.

use std::time::Duration;

use glide_path_ai::{ais, default_ai};
use glide_path_rules::{Catalogue, GlidePath};
use tabletop_core::{Engine, Status};
use tabletop_session::{SeatStatus, Strategy};

#[test]
fn every_ai_finishes_every_scenario() -> Result<(), String> {
    let catalogue = Catalogue::bundled().map_err(|e| e.to_string())?;
    for ai in ais() {
        for info in catalogue.scenarios() {
            let scenario = catalogue.scenario(&info.id).map_err(|e| e.to_string())?;
            for seed in 0..10 {
                let (mut engine, _) =
                    Engine::<GlidePath>::new(scenario.clone(), seed).map_err(|e| e.to_string())?;
                let mut pilots = [(ai.make)(), (ai.make)()];
                let mut steps = 0;
                while let Status::Awaiting(seats) = engine.status() {
                    let seat = *seats.first().ok_or("nobody awaited")?;
                    let status = SeatStatus::new(seat, engine.status(), engine.deadline());
                    let pilot = pilots
                        .get_mut(usize::from(seat != glide_path_rules::Seat::Captain))
                        .ok_or("no pilot")?;
                    let action = pilot
                        .choose(&engine.view(seat), &status)
                        .ok_or_else(|| format!("{} found no action", ai.name))?;
                    engine
                        .submit(seat, action, Duration::ZERO)
                        .map_err(|e| format!("{} {} seed {seed}: {e}", ai.name, info.id))?;
                    steps += 1;
                    if steps > 1000 {
                        return Err("the game did not end".to_owned());
                    }
                }
            }
        }
    }
    assert_eq!(default_ai().id, "random");
    Ok(())
}
