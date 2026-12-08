//! What things are, for the pointer, and what to do now.

use glide_path_rules::{AltitudeStep, SeatRule, Slot, StationKind, Step, Weather};

use super::Input;
use crate::ui::art::Zone;

/// What a station does.
pub(super) const fn station(station: StationKind) -> &'static str {
    match station {
        StationKind::Attitude => {
            "Attitude: one die each, both required. The difference turns the plane."
        }
        StationKind::Thrust => "Thrust: one die each, both required. The sum is the speed.",
        StationKind::Comms => {
            "Comms: a die clears one traffic token that many segments ahead, less one."
        }
        StationKind::Gear => "Gear: Captain, any order. Each leg raises the low speed limit by 1.",
        StationKind::Flaps => {
            "Flaps: First Officer, in order. Each stage raises the high speed limit by 1."
        }
        StationKind::Brakes => "Brakes: Captain, in order. Each brake raises the brake rating.",
        StationKind::Focus => "Focus: a die here gains a Focus token (up to the limit).",
        StationKind::Fuel => {
            "Fuel: a die here burns that much fuel; with none, the round end burns 6."
        }
        StationKind::Training => "Training: a die here moves the trainee token.",
        StationKind::IcyRung => {
            "Icy Brakes: both slots of a rung, with its value, complete it. Rungs go in order."
        }
        StationKind::Fault => "Fault: a die of the matching value clears it.",
    }
}

/// A slot: which values it takes, and whether it is out of use.
pub(super) fn slot(slot: &Slot, values: &str, disabled: bool) -> String {
    let who = match slot.seat {
        SeatRule::Only(seat) => seat.to_string(),
        SeatRule::Either => "either pilot".to_owned(),
    };
    if slot.blocked {
        format!("{}: blocked; it cannot be used.", slot.id)
    } else if disabled {
        format!("{}: a fault prevents placement here.", slot.id)
    } else {
        format!("{}: takes {values}, for {who}.", slot.id)
    }
}

/// A route segment.
pub(super) fn segment(runway: bool) -> String {
    if runway {
        "The runway: land here, slow enough and level.".to_owned()
    } else {
        "A route segment. The plane cannot move past traffic.".to_owned()
    }
}

/// Traffic tokens on a segment.
pub(super) fn traffic(count: u8) -> String {
    format!("{count} traffic: the plane cannot leave until it is cleared.")
}

/// Traffic dice printed on a segment.
pub(super) fn traffic_dice(count: u8) -> String {
    format!("While the plane is here, each round adds traffic from {count} die rolls.")
}

/// A heading limit.
pub(super) fn heading(tilts: &[String]) -> String {
    format!(
        "Heading: the plane may leave with tilt {} only.",
        tilts.join(" or ")
    )
}

/// A descent step.
pub(super) fn step(step: &AltitudeStep, ground: bool) -> String {
    if ground {
        "The ground: the plane must be on the runway by now.".to_owned()
    } else if step.weather.is_empty() {
        format!("{} ft: one round.", step.altitude)
    } else {
        format!("{} ft: one round, with weather.", step.altitude)
    }
}

/// A weather badge.
pub(super) const fn weather(weather: Weather) -> &'static str {
    match weather {
        Weather::Turbulence => "Turbulence: each placement rerolls the pilot's other dice.",
        Weather::LowVisibility => "Low visibility: some dice stay in reserve until later.",
    }
}

/// The tilt dial.
pub(super) fn tilt(tilt: i8, max: i8) -> String {
    format!("Tilt {tilt:+}. Past \u{b1}{max} the plane spins out.")
}

/// A cell of the speed scale.
pub(super) fn speed(speed: u8, zone: Zone) -> String {
    let moves = match zone {
        Zone::Slow => "the plane stays",
        Zone::Steady => "the plane moves 1 segment",
        Zone::Fast => "the plane moves 2 segments",
    };
    format!("Speed {speed}: {moves}.")
}

/// What to do now, in a few words.
pub(super) fn guide(input: Input<'_>) -> String {
    let has = |want: fn(&Step) -> bool| input.choices.iter().any(|c| want(c.step()));
    if input.choices.is_empty() {
        "Nothing to do right now.".to_owned()
    } else if input.steps.is_empty()
        && matches!(input.view.phase, glide_path_rules::Phase::Stalled { .. })
    {
        "No die fits: use an ability or decline.".to_owned()
    } else if input.steps.is_empty()
        && let glide_path_rules::Phase::Window {
            window: glide_path_rules::Window::Synchronisation { value, .. },
            ..
        } = &input.view.phase
    {
        format!("Place the Traffic die showing {value} on a lit slot.")
    } else if input.steps.is_empty()
        && let glide_path_rules::Phase::Window {
            window: glide_path_rules::Window::WorkingTogether { by, value, .. },
            ..
        } = input.view.phase
    {
        format!("{by} offered a {value}. Pick a die to exchange.")
    } else if has(|s| matches!(s, Step::Ready)) {
        "Talk it over, then press Ready.".to_owned()
    } else if has(|s| matches!(s, Step::Reroll(_))) {
        "Mark the dice to reroll, then confirm.".to_owned()
    } else if has(|s| matches!(s, Step::Token(_))) {
        "Pick a slot for the trainee token.".to_owned()
    } else if has(|s| matches!(s, Step::Focus(_))) {
        let value = input
            .die()
            .map_or_else(String::new, |v| format!(" on the {v}"));
        format!("Choose no Focus or click a Focus token to adjust the die{value}.")
    } else if has(|s| matches!(s, Step::Slot(_))) {
        let value = input
            .die()
            .map_or_else(String::new, |v| format!(" for the {v}"));
        format!("Pick a lit slot{value}.")
    } else if let Some(Step::Ability(ability)) = input.steps.first() {
        format!("Pick a die for {ability}.")
    } else {
        "Pick a die from your hand.".to_owned()
    }
}
