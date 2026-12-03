//! The cockpit as text.

use glide_path_rules::{CockpitView, Phase, SeatRule, Slot, StationKind};

const STATIONS: [StationKind; 7] = [
    StationKind::Attitude,
    StationKind::Thrust,
    StationKind::Comms,
    StationKind::Gear,
    StationKind::Flaps,
    StationKind::Brakes,
    StationKind::Focus,
];

/// The cockpit as `view.me` sees it, one line per entry.
pub(crate) fn cockpit(view: &CockpitView) -> Vec<String> {
    let altitude = view.descent.step().map_or(0, |s| s.altitude);
    let rounds = view.descent.steps.len();
    let mut lines = vec![
        format!(
            "Round {}/{rounds}   Altitude {altitude} ft{}   {} ({})",
            view.round,
            if view.descent.is_final() {
                " (final)"
            } else {
                ""
            },
            view.route.name,
            view.descent.name,
        ),
        route(view),
        format!(
            "Tilt {:+} (max ±{})   Drag {}–{}   Brakes {}   Focus {}   Retry {} (+{} to come)   \
             Traffic supply {}",
            view.tilt,
            view.tuning.max_tilt,
            view.low,
            view.high,
            view.brake_rating,
            view.focus,
            view.retry,
            view.retry_supply,
            view.traffic_supply,
        ),
    ];
    if let Some(speed) = view.final_speed {
        lines.push(format!("Final speed {speed}"));
    }
    for station in STATIONS {
        let slots: Vec<String> = view.panel.station(station).map(slot).collect();
        lines.push(format!("  {:<9} {}", station.to_string(), slots.join(" ")));
    }
    let mut hand: Vec<String> = view.hand.iter().map(|d| d.value.to_string()).collect();
    if hand.is_empty() {
        hand.push("none".to_owned());
    }
    lines.push(format!(
        "{} dice: {}   {} has {} dice left",
        view.me,
        hand.join(" "),
        view.me.partner(),
        view.partner_dice
    ));
    lines.push(phase(view));
    lines
}

/// The route: each segment's traffic (`.` for none), `^` where the heading is restricted,
/// the plane's segment in brackets, the runway last.
fn route(view: &CockpitView) -> String {
    let runway = view.route.runway();
    let segments: Vec<String> = view
        .route
        .segments
        .iter()
        .enumerate()
        .map(|(index, segment)| {
            let mut text = if index == runway {
                "RWY".to_owned()
            } else if segment.traffic > 0 {
                segment.traffic.to_string()
            } else {
                ".".to_owned()
            };
            if let Some(heading) = &segment.heading {
                let tilts: Vec<String> = heading.iter().map(|t| format!("{t:+}")).collect();
                text.push('^');
                text.push_str(&tilts.join("/"));
            }
            if index == view.route.current {
                format!("[{text}]")
            } else {
                format!(" {text} ")
            }
        })
        .collect();
    format!("Route:{}", segments.join(""))
}

/// One slot: its values and seat, then the die on it, `*` once deployed, `X` if blocked.
fn slot(slot: &Slot) -> String {
    let seat = match slot.seat {
        SeatRule::Only(seat) => format!(" {seat}"),
        SeatRule::Either => String::new(),
    };
    let state = if slot.blocked {
        " X".to_owned()
    } else if let Some(placed) = slot.occupant {
        format!(" ={}", placed.value)
    } else if slot.deployed {
        " *".to_owned()
    } else {
        String::new()
    };
    format!("[{}{seat}{state}]", slot.values)
}

fn phase(view: &CockpitView) -> String {
    match &view.phase {
        Phase::Briefing { ready } if ready.contains(&view.me) => {
            format!("Briefing: waiting for {}.", view.me.partner())
        }
        Phase::Briefing { .. } => "Briefing: talk it over, then confirm you are ready.".to_owned(),
        Phase::Placement { active, .. } if *active == view.me => "Your turn to place.".to_owned(),
        Phase::Placement { active, .. } => format!("{active} is placing."),
        Phase::Reroll { done, .. } if done.contains(&view.me) => {
            format!("Waiting for {} to reroll.", view.me.partner())
        }
        Phase::Reroll { .. } => "Choose dice to reroll.".to_owned(),
        Phase::Finished(outcome) => outcome.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glide_path_rules::{Catalogue, GlidePath, Seat};
    use tabletop_core::Engine;

    #[test]
    fn the_cockpit_shows_route_panel_and_hand() -> Result<(), String> {
        let catalogue = Catalogue::bundled().map_err(|e| e.to_string())?;
        let scenario = catalogue.scenario("S01").map_err(|e| e.to_string())?;
        let (engine, _) = Engine::<GlidePath>::new(scenario, 1).map_err(|e| e.to_string())?;
        let text = cockpit(&engine.view(Seat::Captain)).join("\n");
        assert!(text.contains("Round 1"), "{text}");
        assert!(text.contains("[RWY]") || text.contains(" RWY "), "{text}");
        assert!(text.contains("Gear"), "{text}");
        assert!(text.contains("CPT dice"), "{text}");
        Ok(())
    }
}
