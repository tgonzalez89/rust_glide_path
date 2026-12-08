//! Artwork geometry and image fitting shared by gameplay and editor previews.

use bevy::prelude::*;

use crate::ui::art::{ArtKey, Board};
use crate::ui::layout::Rect;

pub(super) fn track_layer() -> impl Bundle {
    (
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            top: px(0),
            width: percent(100),
            height: percent(100),
            ..default()
        },
        ZIndex(-1),
        Pickable::IGNORE,
    )
}

pub(super) fn bundle(
    key: ArtKey,
    image: Handle<Image>,
    rect: Rect,
    turn: f32,
) -> (Node, ImageNode, UiTransform) {
    let mode = if matches!(
        key,
        ArtKey::ApproachTrack(..)
            | ArtKey::AltitudeTrack(..)
            | ArtKey::ScenarioArtwork(..)
            | ArtKey::BoardArtwork(..)
            | ArtKey::Plate(
                Board::Main
                    | Board::Fuel
                    | Board::Trainee
                    | Board::Icy
                    | Board::Faults
                    | Board::Wind
            )
    ) {
        NodeImageMode::Stretch
    } else {
        NodeImageMode::Auto
    };
    (
        Node {
            position_type: PositionType::Absolute,
            left: px(rect.x),
            top: px(rect.y),
            width: px(rect.w),
            height: px(rect.h),
            ..default()
        },
        ImageNode {
            image_mode: mode,
            visual_box: VisualBox::BorderBox,
            ..ImageNode::new(image)
        },
        UiTransform::from_rotation(Rot2::degrees(turn)),
    )
}
