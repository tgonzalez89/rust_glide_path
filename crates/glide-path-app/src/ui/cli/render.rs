//! The cockpit as text.

use glide_path_rules::{
    AbilityState, CockpitView, Phase, RouteEvent, SeatRule, Slot, StationKind, Window,
};

const STATIONS: [StationKind; 11] = [
    StationKind::Attitude,
    StationKind::Thrust,
    StationKind::Comms,
    StationKind::Gear,
    StationKind::Flaps,
    StationKind::Brakes,
    StationKind::IcyRung,
    StationKind::Focus,
    StationKind::Fuel,
    StationKind::Training,
    StationKind::Fault,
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
            view.focus_tokens,
            view.retry,
            view.retry_supply,
            view.traffic_supply,
        ),
    ];
    if let Some(speed) = view.final_speed {
        lines.push(format!("Final speed {speed}"));
    }
    lines.extend(modules(view));
    for station in STATIONS {
        let slots: Vec<String> = view
            .panel
            .station(station)
            .map(|s| slot(s, view.disabled(s.id)))
            .collect();
        if !slots.is_empty() {
            lines.push(format!("  {:<10} {}", station.to_string(), slots.join(" ")));
        }
    }
    let mut hand: Vec<String> = view.hand.iter().map(|d| d.value.to_string()).collect();
    if hand.is_empty() {
        hand.push("none".to_owned());
    }
    let reserve = |n: u8| {
        if n > 0 {
            format!(" (+{n} in reserve)")
        } else {
            String::new()
        }
    };
    lines.push(format!(
        "{} dice: {}{}   {} has {} dice left{}",
        view.me,
        hand.join(" "),
        reserve(view.reserve),
        view.me.partner(),
        view.partner_dice,
        reserve(view.partner_reserve),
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
            for event in &segment.events {
                text.push_str(match event {
                    RouteEvent::Fault => "!Fault",
                    RouteEvent::RadioSilence => "!RadioSilence",
                });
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

/// The modules' state and this round's weather, one line each.
fn modules(view: &CockpitView) -> Vec<String> {
    let m = &view.modules;
    let mut lines = Vec::new();
    if !view.weather().is_empty() {
        let weather: Vec<String> = view.weather().iter().map(|w| format!("{w:?}")).collect();
        lines.push(format!("Weather: {}", weather.join(", ")));
    }
    if let Some(fuel) = &m.fuel {
        let leak = if fuel.leak { " (leaking)" } else { "" };
        lines.push(format!("Fuel {}{leak}", fuel.level_label()));
    }
    if let Some(trainee) = &m.trainee {
        let row: Vec<String> = trainee.row.iter().map(ToString::to_string).collect();
        lines.push(format!(
            "Trainee tokens (CPT end ... FO end): {}",
            row.join(" ")
        ));
    }
    if let Some(wind) = &m.wind {
        lines.push(format!(
            "Wind dial at {}: speed {:+}",
            wind.position,
            wind.modifier()
        ));
    }
    if let Some(icy) = &m.icy {
        lines.push(format!(
            "Icy Brakes: {}/{} rungs completed",
            icy.completed,
            icy.rungs.len()
        ));
    }
    if let Some(faults) = &m.faults {
        let active: Vec<String> = faults.active.iter().map(ToString::to_string).collect();
        lines.push(format!(
            "Faults: {} hidden; active: {}",
            faults.hidden.len(),
            if active.is_empty() {
                "none".to_owned()
            } else {
                active.join("; ")
            }
        ));
    }
    if m.engine_out {
        lines.push("Engines out: the plane advances 1 segment each round".to_owned());
    }
    if m.radio_silence {
        lines.push("Radio silence: marked route spaces skip the next briefing".to_owned());
    }
    let a = &view.abilities;
    if !a.in_play.is_empty() {
        let abilities: Vec<String> = a
            .in_play
            .iter()
            .map(|ability| {
                let state = match view.ability_state(*ability) {
                    Some(AbilityState::Passive) => "always on",
                    Some(AbilityState::Ready) => "ready",
                    Some(AbilityState::Used) | None => "used",
                };
                format!("{ability} ({state})")
            })
            .collect();
        lines.push(format!("Abilities: {}", abilities.join(", ")));
    }
    lines
}

/// One slot: its values and seat, then the die on it, `*` once deployed, `X` if blocked,
/// `!` while a fault disables it.
fn slot(slot: &Slot, disabled: bool) -> String {
    let seat = match slot.seat {
        SeatRule::Only(seat) => format!(" {seat}"),
        SeatRule::Either => String::new(),
    };
    let state = if slot.blocked {
        " X".to_owned()
    } else if let Some(placed) = slot.occupant {
        if placed.trainee_token {
            format!(" ={} (trainee)", placed.value)
        } else {
            format!(" ={}", placed.value)
        }
    } else if slot.deployed {
        " *".to_owned()
    } else {
        String::new()
    };
    let fault = if disabled { "!" } else { "" };
    format!("[{}{seat}{state}{fault}]", slot.values)
}

fn phase(view: &CockpitView) -> String {
    match &view.phase {
        Phase::Briefing { ready } if ready.contains(&view.me) => {
            format!("Briefing: waiting for {}.", view.me.partner())
        }
        Phase::Briefing { .. } => "Briefing: talk it over, then confirm you are ready.".to_owned(),
        Phase::Placement { active, .. } if *active == view.me => "Your turn to place.".to_owned(),
        Phase::Placement { active, .. } => format!("{active} is placing."),
        Phase::Stalled { .. } => "No die fits: use an ability or decline.".to_owned(),
        Phase::Reroll { done, .. } if done.contains(&view.me) => {
            format!("Waiting for {} to reroll.", view.me.partner())
        }
        Phase::Reroll { .. } => "Choose dice to reroll.".to_owned(),
        Phase::Window {
            window: Window::WorkingTogether { by, value, .. },
            waiting,
        } if waiting.contains(&view.me) => {
            format!("Working Together: {by} offered {value}; choose a die to exchange.")
        }
        Phase::Window {
            window: Window::Synchronisation { value, .. },
            waiting,
        } if waiting.contains(&view.me) => {
            format!("Synchronisation: place the Traffic die showing {value}.")
        }
        Phase::Window { window, .. } => {
            format!("Waiting for the other pilot ({}).", window.ability())
        }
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
        let catalogue =
            Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
                .map_err(|e| e.to_string())?;
        let scenario = catalogue.scenario("S00").map_err(|e| e.to_string())?;
        let (engine, _) = Engine::<GlidePath>::new(scenario, 1).map_err(|e| e.to_string())?;
        let text = cockpit(&engine.view(Seat::Captain)).join("\n");
        assert!(text.contains("Round 1"), "{text}");
        assert!(text.contains("[RWY]") || text.contains(" RWY "), "{text}");
        assert!(text.contains("Gear"), "{text}");
        assert!(text.contains("CPT dice"), "{text}");
        Ok(())
    }

    #[test]
    fn route_events_and_radio_silence_are_visible() -> Result<(), String> {
        let catalogue =
            Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
                .map_err(|e| e.to_string())?;
        for (id, marker) in [("S10", "!Fault"), ("S09", "!RadioSilence")] {
            let scenario = catalogue.scenario(id).map_err(|e| e.to_string())?;
            let (engine, _) = Engine::<GlidePath>::new(scenario, 1).map_err(|e| e.to_string())?;
            let text = cockpit(&engine.view(Seat::Captain)).join("\n");
            assert!(text.contains(marker), "{text}");
            if id == "S09" {
                assert!(text.contains("Radio silence:"));
            }
        }
        Ok(())
    }
}
