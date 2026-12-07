use serde::{Deserialize, Serialize};

use crate::ui::art::{ArtKey, Board};

/// A physical component whose size is shared across its artwork variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) enum ComponentKind {
    Board(Board),
    PlayerDie,
    TrafficDie,
    Trainee,
    FuelLeak,
    Focus,
    Retry,
    Traffic,
    Penguin,
    Fault,
    Blocker,
    #[serde(alias = "BlueDrag", alias = "OrangeDrag", alias = "Brake")]
    PlaneMarker,
    Fuel,
    Switch,
    Axis,
    WindPlane,
    AbilityCard,
    ScenarioHeader,
    ApproachTrack,
    AltitudeTrack,
}

impl ComponentKind {
    #[cfg(feature = "bevy")]
    pub(crate) const ALL: [Self; 25] = [
        Self::Board(Board::Main),
        Self::Board(Board::Fuel),
        Self::Board(Board::Trainee),
        Self::Board(Board::Icy),
        Self::Board(Board::Faults),
        Self::Board(Board::Wind),
        Self::PlayerDie,
        Self::TrafficDie,
        Self::Trainee,
        Self::FuelLeak,
        Self::Focus,
        Self::Retry,
        Self::Traffic,
        Self::Penguin,
        Self::Fault,
        Self::Blocker,
        Self::PlaneMarker,
        Self::Fuel,
        Self::Switch,
        Self::Axis,
        Self::WindPlane,
        Self::AbilityCard,
        Self::ScenarioHeader,
        Self::ApproachTrack,
        Self::AltitudeTrack,
    ];

    pub(crate) const fn of(art: ArtKey) -> Option<Self> {
        Some(match art {
            ArtKey::Plate(board)
                if matches!(
                    board,
                    Board::Main
                        | Board::Fuel
                        | Board::Trainee
                        | Board::Icy
                        | Board::Faults
                        | Board::Wind
                ) =>
            {
                Self::Board(board)
            }
            ArtKey::Die(..) => Self::PlayerDie,
            ArtKey::TrafficFace(_) | ArtKey::TrafficDie => Self::TrafficDie,
            ArtKey::TraineeToken(_) => Self::Trainee,
            ArtKey::FuelLeakMarker => Self::FuelLeak,
            ArtKey::Focus => Self::Focus,
            ArtKey::Retry => Self::Retry,
            ArtKey::Traffic => Self::Traffic,
            ArtKey::Penguin => Self::Penguin,
            ArtKey::Fault(_) => Self::Fault,
            ArtKey::Blocker => Self::Blocker,
            ArtKey::DragMarker(_) | ArtKey::BrakeMarker => Self::PlaneMarker,
            ArtKey::FuelMarker => Self::Fuel,
            ArtKey::Switch => Self::Switch,
            ArtKey::Axis => Self::Axis,
            ArtKey::WindPlane => Self::WindPlane,
            ArtKey::Ability(_) => Self::AbilityCard,
            ArtKey::ScenarioArtwork(_) | ArtKey::ScenarioHeader => Self::ScenarioHeader,
            ArtKey::ApproachTrack(_) => Self::ApproachTrack,
            ArtKey::AltitudeTrack(_) => Self::AltitudeTrack,
            _ => return None,
        })
    }

    #[cfg(feature = "bevy")]
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Board(Board::Main) => "Main board",
            Self::Board(Board::Fuel) => "Fuel board",
            Self::Board(Board::Trainee) => "Trainee board",
            Self::Board(Board::Icy) => "Icy board",
            Self::Board(Board::Faults) => "Fault board",
            Self::Board(Board::Wind) => "Wind board",
            Self::Board(_) => "Board",
            Self::PlayerDie => "Player dice",
            Self::TrafficDie => "Traffic dice",
            Self::Trainee => "Trainee tokens",
            Self::FuelLeak => "Fuel leak marker",
            Self::Focus => "Focus tokens",
            Self::Retry => "Retry tokens",
            Self::Traffic => "Traffic tokens",
            Self::Penguin => "Penguin tokens",
            Self::Fault => "Alarm tokens",
            Self::Blocker => "Blocker tokens",
            Self::PlaneMarker => "Plane markers (blue / orange / red)",
            Self::Fuel => "Fuel marker",
            Self::Switch => "Switch",
            Self::Axis => "Axis",
            Self::WindPlane => "Wind plane",
            Self::AbilityCard => "Ability cards",
            Self::ScenarioHeader => "Scenario headers",
            Self::ApproachTrack => "Approach tracks",
            Self::AltitudeTrack => "Altitude tracks",
        }
    }
}

type Sizes = Vec<(ComponentKind, (f32, f32))>;

pub(super) fn deserialize<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Sizes, D::Error> {
    let values = Vec::<(ComponentKind, (f32, f32))>::deserialize(deserializer)?;
    let mut sizes = Vec::new();
    for (kind, size) in values {
        if kind == ComponentKind::PlaneMarker
            && let Some((_, previous)) = sizes.iter().find(|(candidate, _)| *candidate == kind)
        {
            if *previous != size {
                return Err(serde::de::Error::custom(
                    "blue/orange/red markers now share one PlaneMarker size; replace conflicting marker entries with one shared size",
                ));
            }
        } else {
            sizes.push((kind, size));
        }
    }
    Ok(sizes)
}

pub(super) fn check(sizes: &[(ComponentKind, (f32, f32))]) -> Result<(), String> {
    for (index, (kind, (width, height))) in sizes.iter().enumerate() {
        if !width.is_finite() || !height.is_finite() || *width <= 0.0 || *height <= 0.0 {
            return Err(format!("{kind:?} size must be finite and positive"));
        }
        if sizes.iter().skip(index + 1).any(|(other, _)| other == kind) {
            return Err(format!("{kind:?} size is listed twice"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{layout::Rect, skin::Skin};
    use glide_path_rules::Seat;

    #[test]
    fn existing_marker_sizes_consolidate_and_all_colours_resize_together() -> Result<(), String> {
        let mut skin = Skin::parse(
            "Skin(version: 6, component_sizes: [(BlueDrag, (19, 30)), (OrangeDrag, (19, 30)), (Brake, (19, 30))])",
        )?;
        assert_eq!(skin.component_sizes.len(), 1);
        for size in [(19.0, 30.0), (25.0, 40.0)] {
            skin.component_sizes.first_mut().ok_or("markers")?.1 = size;
            for art in [
                ArtKey::DragMarker(Seat::Captain),
                ArtKey::DragMarker(Seat::FirstOfficer),
                ArtKey::BrakeMarker,
            ] {
                let rect = skin.component_rect(art, Rect::new(100.0, 200.0, 1.0, 1.0));
                assert_eq!((rect.w, rect.h), size);
            }
        }
        assert!(
            Skin::parse(
                "Skin(version: 6, component_sizes: [(BlueDrag, (19, 30)), (Brake, (20, 30))])"
            )
            .is_err_and(|error| error.contains("one shared size"))
        );
        Ok(())
    }
}
