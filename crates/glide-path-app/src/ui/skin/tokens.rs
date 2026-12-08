use serde::{Deserialize, Serialize};

use crate::ui::art::{ArtKey, Board};

/// A physical component whose size is shared across its artwork variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) enum ComponentKind {
    Board(Board),
    Die,
    Trainee,
    FuelLeak,
    Focus,
    Retry,
    Traffic,
    Fault,
    Blocker,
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
    pub(crate) const fn track(self) -> Option<super::track::Kind> {
        match self {
            Self::ApproachTrack => Some(super::track::Kind::Approach),
            Self::AltitudeTrack => Some(super::track::Kind::Altitude),
            _ => None,
        }
    }

    #[cfg(feature = "bevy")]
    pub(crate) const ALL: [Self; 23] = [
        Self::Board(Board::Main),
        Self::Board(Board::Fuel),
        Self::Board(Board::Trainee),
        Self::Board(Board::Icy),
        Self::Board(Board::Faults),
        Self::Board(Board::Wind),
        Self::Die,
        Self::Trainee,
        Self::FuelLeak,
        Self::Focus,
        Self::Retry,
        Self::Traffic,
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
            ArtKey::Die(..) | ArtKey::TrafficFace(_) | ArtKey::TrafficDie => Self::Die,
            ArtKey::TraineeToken(_) => Self::Trainee,
            ArtKey::FuelLeakMarker => Self::FuelLeak,
            ArtKey::Focus => Self::Focus,
            ArtKey::Retry => Self::Retry,
            ArtKey::Traffic | ArtKey::Penguin => Self::Traffic,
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
            Self::Die => "Dice (player / traffic)",
            Self::Trainee => "Trainee tokens",
            Self::FuelLeak => "Fuel leak marker",
            Self::Focus => "Focus tokens",
            Self::Retry => "Retry tokens",
            Self::Traffic => "Traffic tokens (airplane / penguin)",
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

pub(super) fn check(sizes: &[(ComponentKind, (f32, f32))]) -> Result<(), String> {
    for (index, (kind, (width, height))) in sizes.iter().enumerate() {
        if kind.track().is_some() {
            return Err("track sizes use track_widths; vertical scaling is not supported".into());
        }
        if let ComponentKind::Board(board) = kind
            && !super::geometry::illustrated(*board)
        {
            return Err(format!(
                "{board:?} is generated and has no physical board size"
            ));
        }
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
    fn dice_and_traffic_variants_follow_their_shared_family_sizes() -> Result<(), String> {
        let mut skin = Skin::parse(
            "Skin(version: 10, component_sizes: [(Die, (53, 53)), (Traffic, (40, 40))])",
        )?;
        for (dice_size, traffic_size) in
            [((53.0, 53.0), (40.0, 40.0)), ((61.0, 57.0), (36.0, 42.0))]
        {
            for (kind, size) in &mut skin.component_sizes {
                *size = if *kind == ComponentKind::Die {
                    dice_size
                } else {
                    traffic_size
                };
            }
            let base = Rect::new(100.0, 200.0, 1.0, 1.0);
            for face in 1..=6 {
                for art in [
                    ArtKey::Die(Seat::Captain, face),
                    ArtKey::Die(Seat::FirstOfficer, face),
                    ArtKey::TrafficFace(face),
                ] {
                    let rect = skin.component_rect(art, base);
                    assert_eq!((rect.w, rect.h), dice_size, "{art:?}");
                }
            }
            let rect = skin.component_rect(ArtKey::TrafficDie, base);
            assert_eq!((rect.w, rect.h), dice_size);
            for art in [ArtKey::Traffic, ArtKey::Penguin] {
                let rect = skin.component_rect(art, base);
                assert_eq!((rect.w, rect.h), traffic_size, "{art:?}");
            }
        }
        Ok(())
    }

    #[test]
    fn all_marker_colours_resize_together_and_legacy_aliases_are_rejected() -> Result<(), String> {
        let mut skin =
            Skin::parse("Skin(version: 10, component_sizes: [(PlaneMarker, (19, 30))])")?;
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
                "Skin(version: 10, component_sizes: [(BlueDrag, (19, 30)), (Brake, (20, 30))])"
            )
            .is_err_and(|error| error.contains("BlueDrag"))
        );
        Ok(())
    }
}
