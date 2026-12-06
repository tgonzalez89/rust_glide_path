//! Conventional paths and portable identifiers for external artwork.

use glide_path_rules::{AbilityId, FaultId, ModuleTag, Seat};

use super::art::{ArtKey, Board};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum IdKind {
    Approach,
    Altitude,
    Scenario,
}

impl IdKind {
    pub(crate) const ALL: [Self; 3] = [Self::Approach, Self::Altitude, Self::Scenario];

    pub(crate) const fn directory(self) -> &'static str {
        match self {
            Self::Approach => "tracks/approach",
            Self::Altitude => "tracks/altitude",
            Self::Scenario => "scenarios",
        }
    }

    pub(crate) const fn key(self, index: usize) -> ArtKey {
        match self {
            Self::Approach => ArtKey::ApproachTrack(index),
            Self::Altitude => ArtKey::AltitudeTrack(index),
            Self::Scenario => ArtKey::ScenarioArtwork(index),
        }
    }
}

/// A portable filesystem name preserving the exact ID.
pub(crate) fn id_filename(id: &str) -> Result<String, String> {
    let device = id.split('.').next().unwrap_or(id).to_ascii_uppercase();
    let reserved = matches!(device.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (device.len() == 4
            && (device.starts_with("COM") || device.starts_with("LPT"))
            && matches!(device.as_bytes().get(3), Some(b'1'..=b'9')));
    if id.is_empty()
        || id.len() > 100
        || matches!(id, "." | "..")
        || id.ends_with(['.', ' '])
        || reserved
        || id.chars().any(|c| {
            c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
    {
        return Err(format!("unsafe or too long artwork ID {id:?}"));
    }
    Ok(format!("{id}.png"))
}

pub(crate) fn filename_id(name: &str) -> Result<String, String> {
    let id = name
        .strip_suffix(".png")
        .ok_or_else(|| format!("invalid ID artwork filename {name:?}"))?;
    if id_filename(id)? != name {
        return Err(format!("invalid ID artwork filename {name:?}"));
    }
    Ok(id.to_owned())
}

/// The fixed filenames and whether the live label remains visible over each image.
#[expect(
    clippy::too_many_lines,
    reason = "The conventional fixed paths are kept together"
)]
pub(crate) fn fixed(key: ArtKey) -> Option<(String, bool)> {
    let (path, label) = match key {
        ArtKey::Plate(board) => (
            format!(
                "boards/{}.png",
                match board {
                    Board::Main => "main",
                    Board::Panel => "panel",
                    Board::Route => "route",
                    Board::RouteOverview => "route_overview",
                    Board::Descent => "descent",
                    Board::Hand => "hand",
                    Board::Instruments => "instruments",
                    Board::Modules => "modules",
                    Board::Fuel => "fuel",
                    Board::Trainee => "trainee",
                    Board::Icy => "icy",
                    Board::Faults => "fault",
                    Board::Wind => "wind",
                    Board::TrackFrame => "track_frame",
                }
            ),
            false,
        ),
        ArtKey::Die(seat, value) if (1..=6).contains(&value) => (
            format!("pieces/dice/{}_{value}.png", seat_name(seat)),
            false,
        ),
        ArtKey::TrafficFace(value) if (1..=6).contains(&value) => {
            (format!("pieces/dice/traffic_{value}.png"), false)
        }
        ArtKey::TraineeToken(value) if (1..=6).contains(&value) => {
            (format!("pieces/tokens/trainee_{value}.png"), false)
        }
        ArtKey::Ability(ability) => (
            format!(
                "cards/{}.png",
                match ability {
                    AbilityId::Anticipation => "anticipation",
                    AbilityId::Adaptation => "adaptation",
                    AbilityId::Mastery => "mastery",
                    AbilityId::Synchronisation => "synchronisation",
                    AbilityId::WorkingTogether => "working_together",
                    AbilityId::Control => "control",
                }
            ),
            false,
        ),
        ArtKey::Fault(fault) => (
            format!(
                "pieces/fault/{}.png",
                match fault {
                    None => "back",
                    Some(FaultId::F1) => "focus",
                    Some(FaultId::F2) => "brakes",
                    Some(FaultId::F3) => "gear",
                    Some(FaultId::F4) => "flaps",
                    Some(FaultId::F5) => "cpt_comms",
                    Some(FaultId::F6) => "fo_comms",
                }
            ),
            false,
        ),
        ArtKey::Plane => ("pieces/tokens/plane.png".into(), false),
        ArtKey::Traffic => ("pieces/tokens/traffic.png".into(), false),
        ArtKey::Penguin => ("pieces/tokens/penguin.png".into(), false),
        ArtKey::Retry => ("pieces/tokens/retry.png".into(), false),
        ArtKey::Focus => ("pieces/tokens/focus.png".into(), false),
        ArtKey::Blocker => ("pieces/tokens/blocker.png".into(), false),
        ArtKey::FuelLeakMarker => ("pieces/tokens/fuel_leak.png".into(), false),
        ArtKey::FuelMarker => ("pieces/markers/fuel.png".into(), false),
        ArtKey::BrakeMarker => ("pieces/markers/brake.png".into(), false),
        ArtKey::DragMarker(Seat::Captain) => ("pieces/markers/drag_low.png".into(), false),
        ArtKey::DragMarker(Seat::FirstOfficer) => ("pieces/markers/drag_high.png".into(), false),
        ArtKey::Switch => ("pieces/markers/switch.png".into(), false),
        ArtKey::Axis => ("pieces/indicators/attitude.png".into(), false),
        ArtKey::WindPlane => ("pieces/indicators/wind.png".into(), false),
        ArtKey::Station(station) => (
            format!(
                "boards/station_{}.png",
                format!("{station:?}").to_ascii_lowercase()
            ),
            true,
        ),
        ArtKey::Module(module) => (format!("boards/module_{}.png", module_name(module)), true),
        ArtKey::Slot(seat) => (
            format!("pieces/tokens/slot_{}.png", optional_seat(seat)),
            true,
        ),
        ArtKey::MainSlot(seat) => (
            format!("pieces/tokens/main_slot_{}.png", optional_seat(seat)),
            true,
        ),
        ArtKey::TrafficDie => ("pieces/dice/traffic.png".into(), true),
        ArtKey::Heading => ("pieces/tokens/heading.png".into(), true),
        ArtKey::RouteEvent(event) => (
            format!(
                "pieces/tokens/route_event_{}.png",
                format!("{event:?}").to_ascii_lowercase()
            ),
            true,
        ),
        ArtKey::Light(on) => (
            format!("pieces/markers/light_{}.png", if on { "on" } else { "off" }),
            true,
        ),
        ArtKey::MainLight(on) => (
            format!(
                "pieces/markers/main_light_{}.png",
                if on { "on" } else { "off" }
            ),
            true,
        ),
        ArtKey::Weather(weather) => (
            format!(
                "pieces/tokens/weather_{}.png",
                format!("{weather:?}").to_ascii_lowercase()
            ),
            true,
        ),
        ArtKey::First(seat) => (format!("pieces/tokens/first_{}.png", seat_name(seat)), true),
        ArtKey::TiltDial => ("pieces/indicators/tilt_dial.png".into(), true),
        ArtKey::Needle => ("pieces/indicators/needle.png".into(), true),
        ArtKey::SpeedCell(zone) => (
            format!("pieces/markers/speed_{zone:?}.png").to_ascii_lowercase(),
            true,
        ),
        ArtKey::Badge(module) => (
            format!("pieces/tokens/badge_{}.png", module_name(module)),
            true,
        ),
        ArtKey::FuelCell => ("pieces/markers/fuel_cell.png".into(), true),
        ArtKey::WindCell => ("pieces/markers/wind_cell.png".into(), true),
        ArtKey::Rung(on) => (
            format!("pieces/markers/rung_{}.png", if on { "on" } else { "off" }),
            true,
        ),
        // Generated widgets have no independent image contract.
        _ => return None,
    };
    Some((path, label))
}

fn module_name(module: ModuleTag) -> String {
    format!("{module:?}").to_ascii_lowercase()
}

const fn optional_seat(seat: Option<Seat>) -> &'static str {
    match seat {
        Some(seat) => seat_name(seat),
        None => "either",
    }
}

const fn seat_name(seat: Seat) -> &'static str {
    match seat {
        Seat::Captain => "cpt",
        Seat::FirstOfficer => "fo",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_use_readable_portable_filenames() -> Result<(), String> {
        let ids = ["YUL", "DUS-1", "S00", "Calm", "Custom approach 1", "é"];
        for id in ids {
            let name = id_filename(id)?;
            assert_eq!(name, format!("{id}.png"));
            assert_eq!(filename_id(&name)?, id);
        }
        for invalid in [
            "",
            ".",
            "..",
            "../x",
            "x\\y",
            "x\n",
            "a:b",
            "name.",
            "name ",
            "CON",
            "com1.txt",
            &"a".repeat(101),
        ] {
            assert!(id_filename(invalid).is_err(), "{invalid:?}");
        }
        for invalid in ["bad.PNG", "../x.png", "CON.png"] {
            assert!(filename_id(invalid).is_err(), "{invalid:?}");
        }
        Ok(())
    }

    #[test]
    fn fixed_paths_are_unique_and_portable() {
        let mut names = Vec::new();
        for key in ArtKey::all() {
            if let Some((path, _)) = fixed(key) {
                assert!(
                    !names.contains(&path.to_ascii_lowercase()),
                    "{key:?}: {path}"
                );
                names.push(path.to_ascii_lowercase());
            }
        }
    }
}
