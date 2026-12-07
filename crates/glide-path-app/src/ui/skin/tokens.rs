use glide_path_rules::Seat;
use serde::{Deserialize, Serialize};

use crate::ui::art::ArtKey;

/// One scale shared by every face and use of a physical token type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub(crate) enum TokenKind {
    Trainee,
    FuelLeak,
    Focus,
    Retry,
    Traffic,
    Penguin,
    Fault,
    Blocker,
    BlueDrag,
    OrangeDrag,
    Brake,
    Fuel,
}

impl TokenKind {
    #[cfg(feature = "bevy")]
    pub(crate) const ALL: [Self; 12] = [
        Self::Trainee,
        Self::FuelLeak,
        Self::Focus,
        Self::Retry,
        Self::Traffic,
        Self::Penguin,
        Self::Fault,
        Self::Blocker,
        Self::BlueDrag,
        Self::OrangeDrag,
        Self::Brake,
        Self::Fuel,
    ];

    pub(crate) const fn of(art: ArtKey) -> Option<Self> {
        Some(match art {
            ArtKey::TraineeToken(_) => Self::Trainee,
            ArtKey::FuelLeakMarker => Self::FuelLeak,
            ArtKey::Focus => Self::Focus,
            ArtKey::Retry => Self::Retry,
            ArtKey::Traffic => Self::Traffic,
            ArtKey::Penguin => Self::Penguin,
            ArtKey::Fault(_) => Self::Fault,
            ArtKey::Blocker => Self::Blocker,
            ArtKey::DragMarker(Seat::Captain) => Self::BlueDrag,
            ArtKey::DragMarker(Seat::FirstOfficer) => Self::OrangeDrag,
            ArtKey::BrakeMarker => Self::Brake,
            ArtKey::FuelMarker => Self::Fuel,
            _ => return None,
        })
    }

    #[cfg(feature = "bevy")]
    pub(crate) const fn art(self) -> ArtKey {
        match self {
            Self::Trainee => ArtKey::TraineeToken(3),
            Self::FuelLeak => ArtKey::FuelLeakMarker,
            Self::Focus => ArtKey::Focus,
            Self::Retry => ArtKey::Retry,
            Self::Traffic => ArtKey::Traffic,
            Self::Penguin => ArtKey::Penguin,
            Self::Fault => ArtKey::Fault(None),
            Self::Blocker => ArtKey::Blocker,
            Self::BlueDrag => ArtKey::DragMarker(Seat::Captain),
            Self::OrangeDrag => ArtKey::DragMarker(Seat::FirstOfficer),
            Self::Brake => ArtKey::BrakeMarker,
            Self::Fuel => ArtKey::FuelMarker,
        }
    }

    #[cfg(feature = "bevy")]
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Trainee => "Trainee tokens (all six)",
            Self::FuelLeak => "Fuel leak marker",
            Self::Focus => "Focus tokens",
            Self::Retry => "Retry tokens",
            Self::Traffic => "Traffic tokens",
            Self::Penguin => "Penguin tokens",
            Self::Fault => "Alarm tokens (all sides)",
            Self::Blocker => "Blocker tokens",
            Self::BlueDrag => "Blue drag marker",
            Self::OrangeDrag => "Orange drag marker",
            Self::Brake => "Brake marker",
            Self::Fuel => "Fuel marker",
        }
    }
}

pub(super) fn check(scales: &[(TokenKind, f32)]) -> Result<(), String> {
    for (index, (kind, scale)) in scales.iter().enumerate() {
        if !scale.is_finite() || *scale <= 0.0 {
            return Err(format!("{kind:?} token scale must be finite and positive"));
        }
        if scales
            .iter()
            .skip(index + 1)
            .any(|(other, _)| other == kind)
        {
            return Err(format!("{kind:?} token scale is listed twice"));
        }
    }
    Ok(())
}
