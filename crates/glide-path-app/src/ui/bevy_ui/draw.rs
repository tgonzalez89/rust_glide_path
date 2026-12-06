//! Drawing a board scene: each element as a node at its anchor, hand-drawn if the skin has an
//! image for its key, else code-drawn.
//!
//! [`code_drawn`] is the exhaustive `match` that gives every [`ArtKey`] a look, so a new key
//! does not compile without one. The skin replaces these looks key by key.

use bevy::color::Mix;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui_widgets::Button;
use glide_path_rules::{AbilityId, ModuleTag, Seat, Tier, Weather};

use super::state::{Hint, UiAction};
use super::widgets::HoverColors;
use super::{ACCENT, DIM_TEXT, TEXT_COLOR};
use crate::ui::art::{ArtKey, Board, Zone};
use crate::ui::layout::{TRACK_DESCENT_X, TRACK_FRAME_HEIGHT, TRACK_FRAME_WIDTH, TRACK_ROUTE_X};
use crate::ui::motion::{Changes, Motion};
use crate::ui::scene::{BoardScene, Click, Element, Look};
use crate::ui::skin::Skin;

use super::animate::Animate;

/// Anchor outlines (F3).
const ANCHOR_OUTLINE: Color = Color::srgb(1.0, 0.25, 0.85);

/// The skin, with its images loading.
#[derive(Resource)]
pub(super) struct SkinArt {
    pub(super) skin: Skin,
    images: Vec<(ArtKey, Handle<Image>)>,
}

impl SkinArt {
    pub(super) fn new(skin: Skin, server: &AssetServer) -> Self {
        let images = skin
            .art
            .iter()
            .map(|art| (art.key, server.load(format!("skin/{}", art.file))))
            .collect();
        Self { skin, images }
    }

    /// The skin built into the binary: each image is decoded now (one that does not decode
    /// is logged and stays code-drawn).
    #[cfg(feature = "embed-assets")]
    pub(super) fn embedded(
        skin: Skin,
        files: &[(&str, &[u8])],
        assets: &mut Assets<Image>,
    ) -> Self {
        use bevy::asset::RenderAssetUsages;
        use bevy::image::{CompressedImageFormats, ImageSampler, ImageType};
        let mut images = Vec::new();
        for art in &skin.art {
            let Some((_, bytes)) = files.iter().find(|(name, _)| *name == art.file) else {
                continue;
            };
            match Image::from_buffer(
                bytes,
                ImageType::Extension("png"),
                CompressedImageFormats::NONE,
                true,
                ImageSampler::Default,
                RenderAssetUsages::default(),
            ) {
                Ok(image) => images.push((art.key, assets.add(image))),
                Err(error) => warn!("{}: {error}", art.file),
            }
        }
        Self { skin, images }
    }

    /// The image for `key`, and whether the element's text shows on it.
    fn image(&self, key: ArtKey) -> Option<(Handle<Image>, bool)> {
        let label = self.skin.art(key)?.label;
        self.images
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, handle)| (handle.clone(), label))
    }
}

/// How boards are painted: the skin, whether anchors are outlined, and what moved since the
/// last time.
#[derive(Clone, Copy)]
pub(super) struct Paint<'a> {
    pub(super) art: &'a SkinArt,
    pub(super) anchors: bool,
    pub(super) changes: &'a Changes,
}

const CAPTAIN: Color = Color::srgb(0.27, 0.48, 0.92);
const FIRST_OFFICER: Color = Color::srgb(0.93, 0.56, 0.22);
const EITHER: Color = Color::srgb(0.55, 0.50, 0.70);
const DARK_TEXT: Color = Color::srgb(0.08, 0.09, 0.12);
const SKY: Color = Color::srgb(0.11, 0.20, 0.34);
const TARMAC: Color = Color::srgb(0.26, 0.27, 0.30);
const PLATE: Color = Color::srgb(0.13, 0.15, 0.20);
const STATION: Color = Color::srgb(0.18, 0.21, 0.27);
const TRAFFIC: Color = Color::srgb(0.85, 0.30, 0.30);
const WARNING: Color = Color::srgb(0.95, 0.80, 0.30);
const LIGHT_ON: Color = Color::srgb(0.35, 0.90, 0.45);
const LIGHT_OFF: Color = Color::srgb(0.10, 0.13, 0.12);
const SELECTED: Color = Color::srgb(1.0, 0.92, 0.45);

/// A module's colour: its widget's title, its badge, its chip on a scenario card.
pub(super) const fn module_color(tag: ModuleTag) -> Color {
    match tag {
        ModuleTag::Fuel | ModuleTag::FuelLeak => Color::srgb(0.92, 0.64, 0.26),
        ModuleTag::Trainee => Color::srgb(0.48, 0.82, 0.52),
        ModuleTag::Wind => Color::srgb(0.45, 0.76, 0.92),
        ModuleTag::IcyRunway => Color::srgb(0.74, 0.90, 0.98),
        ModuleTag::SystemFaults => Color::srgb(0.94, 0.45, 0.42),
        ModuleTag::RadioSilence => Color::srgb(0.72, 0.64, 0.90),
        ModuleTag::Timer => Color::srgb(0.96, 0.86, 0.42),
        ModuleTag::StuckGear => Color::srgb(0.72, 0.72, 0.76),
        ModuleTag::EngineOut => Color::srgb(0.96, 0.55, 0.36),
        ModuleTag::LateClearance => Color::srgb(0.74, 0.64, 0.96),
    }
}

/// An ability card's colour.
const fn ability_color(ability: AbilityId) -> Color {
    match ability {
        AbilityId::Anticipation => Color::srgb(0.20, 0.40, 0.55),
        AbilityId::Adaptation => Color::srgb(0.38, 0.30, 0.56),
        AbilityId::Mastery => Color::srgb(0.50, 0.28, 0.44),
        AbilityId::Synchronisation => Color::srgb(0.22, 0.46, 0.40),
        AbilityId::WorkingTogether => Color::srgb(0.52, 0.38, 0.22),
        AbilityId::Control => Color::srgb(0.30, 0.44, 0.24),
    }
}

/// A difficulty tier's colour.
pub(super) const fn tier_color(tier: Tier) -> Color {
    match tier {
        Tier::Routine => Color::srgb(0.36, 0.72, 0.46),
        Tier::Challenging => Color::srgb(0.40, 0.62, 0.95),
        Tier::Expert => Color::srgb(0.94, 0.62, 0.30),
        Tier::Legendary => Color::srgb(0.90, 0.36, 0.40),
    }
}

/// Where a label sits in its element.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Centre,
    TopLeft,
    TopCentre,
    Left,
}

/// A code-drawn look.
#[derive(Debug, Clone, Copy)]
struct Style {
    fill: Color,
    text: Color,
    font: f32,
    radius: f32,
    place: Place,
}

impl Style {
    const fn piece(fill: Color, text: Color, font: f32, radius: f32) -> Self {
        Self {
            fill,
            text,
            font,
            radius,
            place: Place::Centre,
        }
    }

    const fn plate(fill: Color, font: f32) -> Self {
        Self {
            fill,
            text: DIM_TEXT,
            font,
            radius: 6.0,
            place: Place::TopLeft,
        }
    }
}

const fn seat_color(seat: Option<Seat>) -> Color {
    match seat {
        Some(Seat::Captain) => CAPTAIN,
        Some(Seat::FirstOfficer) => FIRST_OFFICER,
        None => EITHER,
    }
}

/// How `art` is drawn without hand-drawn art.
fn code_drawn(art: ArtKey) -> Style {
    match art {
        ArtKey::Plate(Board::Hand | Board::TrackFrame) => Style::plate(Color::NONE, 12.0),
        ArtKey::Plate(
            Board::Main
            | Board::Panel
            | Board::Route
            | Board::RouteOverview
            | Board::Descent
            | Board::Instruments
            | Board::Modules
            | Board::Fuel
            | Board::Trainee
            | Board::Icy
            | Board::Faults
            | Board::Wind,
        ) => Style::plate(PLATE, 12.0),
        ArtKey::RouteSegment | ArtKey::ApproachTrack(..) => Style::plate(SKY, 12.0),
        ArtKey::ScenarioHeader | ArtKey::ScenarioArtwork(..) => Style::plate(STATION, 9.0),
        ArtKey::RouteSpace => Style::piece(Color::NONE, Color::NONE, 1.0, 0.0),
        // The last tile of each track is the ground.
        ArtKey::Runway | ArtKey::Ground => Style::plate(TARMAC, 13.0),
        ArtKey::DescentStep => Style::plate(SKY, 13.0),
        ArtKey::Station(_) => Style::plate(STATION, 13.0),
        ArtKey::Slot(seat) => Style::piece(seat_color(seat).with_alpha(0.3), TEXT_COLOR, 13.0, 6.0),
        ArtKey::MainSlot(seat) => {
            Style::piece(seat_color(seat).mix(&PLATE, 0.55), Color::WHITE, 13.0, 6.0)
        }
        ArtKey::Die(seat, _) => Style::piece(seat_color(Some(seat)), Color::WHITE, 24.0, 8.0),
        ArtKey::Plane => Style::piece(Color::WHITE, DARK_TEXT, 11.0, 14.0),
        ArtKey::Traffic => Style::piece(Color::NONE, Color::WHITE, 10.0, 0.0),
        ArtKey::TrafficDie | ArtKey::TrafficFace(_) => {
            Style::piece(Color::WHITE, DARK_TEXT, 11.0, 4.0)
        }
        ArtKey::Heading => Style::piece(WARNING, DARK_TEXT, 11.0, 4.0),
        ArtKey::RouteEvent(_) => Style::piece(TRAFFIC, Color::WHITE, 9.0, 4.0),
        ArtKey::Retry => Style::piece(ACCENT, DARK_TEXT, 13.0, 12.0),
        ArtKey::Blocker => Style::piece(Color::srgba(0.05, 0.05, 0.05, 0.85), TRAFFIC, 26.0, 6.0),
        ArtKey::Light(on) => {
            Style::piece(if on { LIGHT_ON } else { LIGHT_OFF }, Color::NONE, 1.0, 3.0)
        }
        ArtKey::MainLight(_) => Style::piece(LIGHT_OFF, Color::NONE, 1.0, 3.0),
        ArtKey::Switch => Style::piece(Color::srgb(0.7, 0.7, 0.7), Color::NONE, 1.0, 6.0),
        ArtKey::Weather(Weather::Turbulence) => Style::piece(WARNING, DARK_TEXT, 10.0, 4.0),
        ArtKey::Weather(Weather::LowVisibility) => {
            Style::piece(Color::srgb(0.70, 0.74, 0.80), DARK_TEXT, 10.0, 4.0)
        }
        ArtKey::First(seat) => Style::piece(seat_color(Some(seat)), Color::WHITE, 11.0, 4.0),
        ArtKey::TiltDial => Style {
            fill: SKY,
            text: DIM_TEXT,
            font: 11.0,
            radius: 56.0,
            place: Place::TopCentre,
        },
        ArtKey::Needle => Style::piece(WARNING, Color::NONE, 1.0, 3.0),
        ArtKey::Axis => Style::piece(Color::NONE, Color::WHITE, 1.0, 0.0),
        ArtKey::DragMarker(seat) => Style::piece(seat_color(Some(seat)), Color::NONE, 1.0, 4.0),
        ArtKey::BrakeMarker => Style::piece(TRAFFIC, Color::NONE, 1.0, 4.0),
        ArtKey::FuelMarker => Style::piece(Color::WHITE, DARK_TEXT, 10.0, 4.0),
        ArtKey::FuelLeakMarker => Style::piece(WARNING, DARK_TEXT, 20.0, 4.0),
        ArtKey::WindPlane => Style::piece(Color::NONE, TEXT_COLOR, 14.0, 0.0),
        ArtKey::SpeedCell(Zone::Slow) => {
            Style::piece(Color::srgb(0.30, 0.34, 0.42), TEXT_COLOR, 12.0, 4.0)
        }
        ArtKey::SpeedCell(Zone::Steady) => {
            Style::piece(Color::srgb(0.20, 0.50, 0.36), TEXT_COLOR, 12.0, 4.0)
        }
        ArtKey::SpeedCell(Zone::Fast) => {
            Style::piece(Color::srgb(0.62, 0.30, 0.24), TEXT_COLOR, 12.0, 4.0)
        }
        ArtKey::Focus => Style::piece(Color::srgb(0.62, 0.48, 0.90), Color::WHITE, 13.0, 13.0),
        ArtKey::Module(tag) => Style {
            fill: PLATE.mix(&module_color(tag), 0.14),
            text: module_color(tag),
            font: 12.0,
            radius: 6.0,
            place: Place::TopLeft,
        },
        ArtKey::Badge(tag) => Style::piece(module_color(tag), DARK_TEXT, 12.0, 4.0),
        ArtKey::FuelCell => Style::piece(module_color(ModuleTag::Fuel), Color::NONE, 1.0, 2.0),
        ArtKey::TraineeToken(_) => {
            Style::piece(module_color(ModuleTag::Trainee), DARK_TEXT, 14.0, 13.0)
        }
        ArtKey::WindCell => Style::piece(SKY, TEXT_COLOR, 12.0, 4.0),
        ArtKey::Rung(true) => Style::piece(LIGHT_ON, DARK_TEXT, 13.0, 4.0),
        ArtKey::Rung(false) => Style::piece(STATION, TEXT_COLOR, 13.0, 4.0),
        ArtKey::Fault(Some(_)) => Style::piece(TRAFFIC, Color::WHITE, 11.0, 4.0),
        ArtKey::Fault(None) => Style::piece(STATION, DIM_TEXT, 14.0, 4.0),
        ArtKey::Ability(ability) => card_background(ability),
        ArtKey::CardTitle => Style::piece(Color::NONE, Color::WHITE, 11.0, 0.0),
        ArtKey::CardDescription => card_description(),
        ArtKey::Readout => Style {
            fill: Color::NONE,
            text: TEXT_COLOR,
            font: 13.0,
            radius: 0.0,
            place: Place::Left,
        },
    }
}

fn card_background(ability: AbilityId) -> Style {
    Style {
        fill: ability_color(ability),
        text: Color::WHITE,
        font: 12.0,
        radius: 6.0,
        place: Place::TopLeft,
    }
}

fn card_description() -> Style {
    Style {
        fill: Color::NONE,
        text: DARK_TEXT,
        font: 10.0,
        radius: 0.0,
        place: Place::TopLeft,
    }
}

/// What a code-drawn element says: most show their label; some draw it their own way.
fn code_text(element: &Element) -> String {
    match element.art {
        ArtKey::Plane => "AC".to_owned(),
        ArtKey::Weather(Weather::Turbulence) => "TURB".to_owned(),
        ArtKey::Weather(Weather::LowVisibility) => "LOW VIS".to_owned(),
        ArtKey::First(seat) => format!("{seat} 1st"),
        _ => element.label.clone(),
    }
}

/// Spawn `board` as a fixed-size node with its elements placed absolutely.
pub(super) fn spawn_board(parent: &mut ChildSpawnerCommands, board: &BoardScene, paint: Paint) {
    parent
        .spawn((
            Node {
                width: px(board.layout.width),
                height: px(board.layout.height),
                flex_shrink: 0.0,
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|area| {
            let id = board.layout.board;
            for (order, element) in board.elements.iter().enumerate() {
                if let Some(rect) = board.rect(element) {
                    let motion = paint.changes.of(id, order);
                    spawn_element(area, element, rect, order, paint.art, motion);
                }
            }
            // Pieces that left shrink away where they were.
            for (element, rect) in paint.changes.gone_from(id) {
                let ghost = Element {
                    click: None,
                    hint: String::new(),
                    ..element.clone()
                };
                spawn_element(area, &ghost, *rect, 0, paint.art, Some(Motion::Vanish));
            }
            if paint.anchors {
                for (_, rect) in board.layout.anchors() {
                    area.spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            left: px(rect.x),
                            top: px(rect.y),
                            width: px(rect.w),
                            height: px(rect.h),
                            border: UiRect::all(px(1)),
                            ..default()
                        },
                        BorderColor::all(ANCHOR_OUTLINE),
                        Pickable::IGNORE,
                    ));
                }
            }
        });
}

fn spawn_element(
    parent: &mut ChildSpawnerCommands,
    element: &Element,
    rect: crate::ui::layout::Rect,
    order: usize,
    art: &SkinArt,
    motion: Option<Motion>,
) {
    let style = code_drawn(element.art);
    let image = art.image(element.art);
    let (fill, border, width) = match element.look {
        Look::Idle => (style.fill, Color::NONE, 0.0),
        Look::Playable => (style.fill, ACCENT, 3.0),
        Look::Selected => (style.fill, SELECTED, 3.0),
        Look::Disabled => (
            if matches!(element.art, ArtKey::MainSlot(_)) {
                PLATE
            } else {
                style.fill.with_alpha(style.fill.alpha() * 0.3)
            },
            Color::NONE,
            0.0,
        ),
    };
    let (justify, align, padding) = match style.place {
        Place::Centre => (JustifyContent::Center, AlignItems::Center, px(0)),
        Place::TopLeft => (JustifyContent::FlexStart, AlignItems::FlexStart, px(4)),
        Place::TopCentre => (JustifyContent::Center, AlignItems::FlexStart, px(10)),
        Place::Left => (JustifyContent::FlexStart, AlignItems::Center, px(0)),
    };
    let mut node = parent.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: px(rect.x),
            top: px(rect.y),
            width: px(rect.w),
            height: px(rect.h),
            border: UiRect::all(px(width)),
            border_radius: BorderRadius::all(px(style.radius)),
            justify_content: justify,
            align_items: align,
            padding: UiRect::all(padding),
            ..default()
        },
        BackgroundColor(fill),
        BorderColor::all(border),
        UiTransform::from_rotation(Rot2::degrees(element.turn)),
    ));
    let shows_text = match &image {
        Some((handle, label)) => {
            let tint = if element.look == Look::Disabled {
                Color::WHITE.with_alpha(0.35)
            } else {
                Color::WHITE
            };
            node.insert((
                image_node(element.art, handle.clone(), tint),
                BackgroundColor(Color::NONE),
            ));
            *label
        }
        None => true,
    };
    let text = if shows_text && !matches!(element.art, ArtKey::Ability(_)) {
        code_text(element)
    } else {
        String::new()
    };
    if !text.is_empty() {
        node.with_child((
            Text::new(text),
            TextFont::from_font_size(style.font),
            TextColor(if element.look == Look::Disabled {
                style.text.with_alpha(0.35)
            } else {
                style.text
            }),
            TextLayout::justify(match style.place {
                Place::Centre | Place::TopCentre => Justify::Center,
                Place::TopLeft | Place::Left => Justify::Left,
            }),
            // The text never hides what is under it from the pointer.
            Pickable::IGNORE,
        ));
    }
    if image.is_none() {
        code_details(&mut node, element.art);
    }
    let hover = if image.is_some() {
        HoverColors {
            idle: Color::NONE,
            hover: Color::WHITE.with_alpha(0.15),
        }
    } else {
        HoverColors {
            idle: fill,
            hover: fill.lighter(0.12),
        }
    };
    make_clickable(&mut node, element, hover, order);
    if let Some(motion) = motion {
        let animate = Animate::new(motion, element.turn);
        node.insert((animate.start(), animate));
    }
}

fn image_node(key: ArtKey, handle: Handle<Image>, tint: Color) -> ImageNode {
    let image = ImageNode::new(handle).with_color(tint);
    if matches!(key, ArtKey::ApproachTrack(..)) {
        image.with_mode(NodeImageMode::Stretch)
    } else {
        image
    }
}

fn code_details(node: &mut EntityCommands, art: ArtKey) {
    match art {
        ArtKey::Plate(Board::TrackFrame) => {
            node.with_children(draw_track_frame);
        }
        ArtKey::Traffic | ArtKey::Axis => {
            node.with_children(draw_traffic_plane);
        }
        ArtKey::MainLight(on) => {
            node.with_children(|parent| draw_main_light(parent, on));
        }
        _ => {}
    }
}

fn draw_main_light(parent: &mut ChildSpawnerCommands, on: bool) {
    parent.spawn((
        Node {
            position_type: PositionType::Absolute,
            right: px(4),
            top: percent(25),
            width: percent(30),
            height: percent(50),
            border_radius: BorderRadius::all(percent(50)),
            ..default()
        },
        BackgroundColor(if on { LIGHT_ON } else { LIGHT_OFF.lighter(0.1) }),
        Pickable::IGNORE,
    ));
}

fn draw_track_frame(parent: &mut ChildSpawnerCommands) {
    let right_window = TRACK_DESCENT_X + 124.0;
    for (x, y, w, h) in [
        (0.0, 0.0, TRACK_ROUTE_X, TRACK_FRAME_HEIGHT),
        (
            TRACK_ROUTE_X + 124.0,
            0.0,
            TRACK_DESCENT_X - TRACK_ROUTE_X - 124.0,
            TRACK_FRAME_HEIGHT,
        ),
        (
            right_window,
            0.0,
            TRACK_FRAME_WIDTH - right_window,
            TRACK_FRAME_HEIGHT,
        ),
        (TRACK_ROUTE_X, 0.0, right_window - TRACK_ROUTE_X, 4.0),
        (
            TRACK_ROUTE_X,
            TRACK_FRAME_HEIGHT - 4.0,
            right_window - TRACK_ROUTE_X,
            4.0,
        ),
    ] {
        parent.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(x),
                top: px(y),
                width: px(w),
                height: px(h),
                ..default()
            },
            BackgroundColor(PLATE),
            Pickable::IGNORE,
        ));
    }
}

fn draw_traffic_plane(parent: &mut ChildSpawnerCommands) {
    for (left, top, width, height) in [
        (42.0, 0.0, 16.0, 100.0),
        (0.0, 36.0, 100.0, 18.0),
        (22.0, 80.0, 56.0, 14.0),
    ] {
        parent.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: percent(left),
                top: percent(top),
                width: percent(width),
                height: percent(height),
                ..default()
            },
            BackgroundColor(Color::WHITE),
            Pickable::IGNORE,
        ));
    }
}

/// A clickable element becomes a button; any element with a hint reacts to the pointer.
fn make_clickable(node: &mut EntityCommands, element: &Element, hover: HoverColors, order: usize) {
    if let Some(click) = element.click {
        let action = match click {
            Click::Pick(index) => UiAction::Pick(index),
            Click::Mark(die) => UiAction::Mark(die),
        };
        node.insert((Button, action, hover));
    } else {
        // A piece on a clickable spot (traffic on a segment) lets the click through.
        node.insert(Pickable {
            should_block_lower: false,
            is_hoverable: true,
        });
    }

    if element.click.is_some() || !element.hint.is_empty() {
        node.insert((
            Hovered::default(),
            Hint {
                text: element.hint.clone(),
                order,
            },
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approach_art_stretches_to_the_track_space_geometry() {
        let track = image_node(ArtKey::ApproachTrack(1, 1), Handle::default(), Color::WHITE);
        assert_eq!(track.image_mode, NodeImageMode::Stretch);
        let header = image_node(
            ArtKey::ScenarioArtwork(1, 1),
            Handle::default(),
            Color::WHITE,
        );
        assert_eq!(header.image_mode, NodeImageMode::Auto);
    }
}
