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
use crate::ui::skin::{ArtDef, Skin, TrackImage};

use super::animate::Animate;

/// Anchor outlines (F3).
const ANCHOR_OUTLINE: Color = Color::srgb(1.0, 0.25, 0.85);

/// The skin, with its successfully decoded images.
#[derive(Resource)]
pub(super) struct SkinArt {
    pub(super) skin: Skin,
    images: Vec<(ArtKey, Handle<Image>)>,
}

fn resolve_id(
    art: &ArtDef,
    skin: &Skin,
    combined: &mut Skin,
    image: &Image,
) -> Result<(ArtKey, Option<TrackImage>, Option<f32>), String> {
    let (ArtKey::ApproachTrack(index)
    | ArtKey::AltitudeTrack(index)
    | ArtKey::ScenarioArtwork(index)) = art.key
    else {
        return Ok((art.key, None, None));
    };
    let (kind, id) = skin.ids.get(index).ok_or("invalid artwork identity")?;
    let mut geometry = skin.image_geometry(*kind, id, image.width(), image.height())?;
    if let Some(track) = &mut geometry
        && *kind == crate::ui::asset_paths::IdKind::Altitude
    {
        track.bind_profile()?;
    }
    let header = if *kind == crate::ui::asset_paths::IdKind::Scenario {
        let width = f32::from(u16::try_from(image.width()).map_err(|_| "header is too wide")?);
        let height = f32::from(u16::try_from(image.height()).map_err(|_| "header is too tall")?);
        if width <= 0.0 || height <= 0.0 {
            return Err("empty header image".into());
        }
        Some(height / width)
    } else {
        None
    };
    let index = if *kind == crate::ui::asset_paths::IdKind::Scenario {
        combined
            .ids
            .iter()
            .position(|entry| entry == &(*kind, id.clone()))
    } else {
        None
    }
    .unwrap_or_else(|| {
        combined.ids.push((*kind, id.clone()));
        combined.ids.len() - 1
    });
    Ok((kind.key(index), geometry, header))
}

fn remember_raw_track(art: &ArtDef, skin: &Skin, combined: &mut Skin, image: &Image, key: ArtKey) {
    if matches!(key, ArtKey::ApproachTrack(_) | ArtKey::AltitudeTrack(_))
        && let (Ok(width), Ok(height)) =
            (u16::try_from(image.width()), u16::try_from(image.height()))
    {
        let width = f32::from(width);
        let pitch = skin.track_reference(art.key).map_or_else(
            || {
                crate::ui::skin::ComponentKind::of(art.key)
                    .map_or(1.0, |kind| skin.component_size(kind).1)
            },
            |(reference_width, reference_pitch)| reference_pitch * width / reference_width,
        );
        combined
            .raw_track_sizes
            .push((key, (width, f32::from(height), pitch)));
    }
}

fn raw_track_key(art: &ArtDef, skin: &Skin, combined: &mut Skin) -> Option<ArtKey> {
    let (ArtKey::ApproachTrack(index) | ArtKey::AltitudeTrack(index)) = art.key else {
        return None;
    };
    let (kind, id) = skin.ids.get(index)?;
    let index = combined.ids.len();
    combined.ids.push((*kind, id.clone()));
    Some(kind.key(index))
}

impl SkinArt {
    #[cfg(test)]
    pub(super) fn new(skin: Skin, root: &std::path::Path, assets: &mut Assets<Image>) -> Self {
        let (art, diagnostics) = Self::from_layers(root, vec![("default", skin)], assets);
        for diagnostic in diagnostics {
            warn!("{diagnostic}");
        }
        art
    }

    /// Decode each layer before merging so unavailable images do not hide lower layers.
    pub(super) fn from_layers(
        root: &std::path::Path,
        layers: Vec<(&str, Skin)>,
        assets: &mut Assets<Image>,
    ) -> (Self, Vec<String>) {
        use bevy::asset::RenderAssetUsages;
        use bevy::image::{CompressedImageFormats, ImageSampler, ImageType};

        let mut combined = Skin::default();
        let mut images = Vec::new();
        let mut diagnostics = Vec::new();
        for (name, skin) in layers {
            for (kind, size) in &skin.component_sizes {
                combined
                    .component_sizes
                    .retain(|(candidate, _)| candidate != kind);
                combined.component_sizes.push((*kind, *size));
            }
            for art in &skin.art {
                let path = root.join(name).join(&art.file);
                let bytes = match std::fs::read(&path) {
                    Ok(bytes) => bytes,
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(error) => {
                        diagnostics
                            .push(format!("{name}: cannot read {}: {error}", path.display()));
                        continue;
                    }
                };
                let image = match Image::from_buffer(
                    &bytes,
                    ImageType::Extension("png"),
                    CompressedImageFormats::NONE,
                    true,
                    ImageSampler::Default,
                    RenderAssetUsages::default(),
                ) {
                    Ok(image) => image,
                    Err(error) => {
                        diagnostics
                            .push(format!("{name}: cannot decode {}: {error}", path.display()));
                        continue;
                    }
                };
                let mut resolved = art.clone();
                let (key, geometry, header) = match resolve_id(art, &skin, &mut combined, &image) {
                    Ok(resolved) => resolved,
                    Err(error) => {
                        diagnostics.push(format!("{name}: {}: {error}", path.display()));
                        let Some(key) = raw_track_key(art, &skin, &mut combined) else {
                            continue;
                        };
                        (key, None, None)
                    }
                };
                resolved.key = key;
                remember_raw_track(art, &skin, &mut combined, &image, key);
                combined
                    .track_images
                    .retain(|(candidate, _)| *candidate != key);
                combined.headers.retain(|(candidate, _)| *candidate != key);
                if let Some(geometry) = geometry {
                    combined.track_images.push((key, geometry));
                }
                if let Some(header) = header {
                    combined.headers.push((key, header));
                }
                combined.art.retain(|entry| entry.key != resolved.key);
                images.retain(|(key, _)| *key != resolved.key);
                let handle = assets.add(image);
                images.push((resolved.key, handle.clone()));
                if let ArtKey::Plate(board) = resolved.key {
                    combined.plates.retain(|plate| plate.board != board);
                    if let Some(plate) = skin.plates.iter().find(|plate| plate.board == board) {
                        if crate::ui::skin::is_illustrated_board(board) {
                            let key = ArtKey::BoardArtwork(combined.board_candidates.len());
                            let mut candidate = resolved.clone();
                            candidate.key = key;
                            combined
                                .board_candidates
                                .push((name.to_owned(), key, plate.clone()));
                            combined.art.push(candidate);
                            images.push((key, handle.clone()));
                        }
                        combined.plates.push(plate.clone());
                    }
                }
                if matches!(
                    resolved.key,
                    ArtKey::ApproachTrack(_) | ArtKey::AltitudeTrack(_)
                ) {
                    combined.track_sources.push((resolved.key, name.to_owned()));
                }
                combined.art.push(resolved);
            }
        }
        (
            Self {
                skin: combined,
                images,
            },
            diagnostics,
        )
    }

    /// The image for `key`, and whether the element's text shows on it.
    pub(super) fn image(&self, key: ArtKey) -> Option<(Handle<Image>, bool)> {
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
        ArtKey::BoardArtwork(_)
        | ArtKey::Plate(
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
        ArtKey::RouteSegment => route_segment_style(),
        ArtKey::ApproachTrack(..) | ArtKey::AltitudeTrack(..) => Style::plate(SKY, 12.0),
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
        ArtKey::Traffic => Style::piece(Color::NONE, Color::WHITE, 10.0, 0.0),
        ArtKey::Penguin => Style::piece(DARK_TEXT, Color::WHITE, 12.0, 12.0),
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

fn route_segment_style() -> Style {
    Style {
        radius: 0.0,
        ..Style::plate(SKY, 12.0)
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
        ArtKey::Penguin => "P".to_owned(),
        ArtKey::Weather(Weather::Turbulence) => "TURB".to_owned(),
        ArtKey::Weather(Weather::LowVisibility) => "LOW VIS".to_owned(),
        ArtKey::First(seat) => format!("{seat} 1st"),
        _ => element.label.clone(),
    }
}

/// Spawn `board` as a fixed-size node with its elements placed absolutely.
pub(super) fn spawn_board(parent: &mut ChildSpawnerCommands, board: &BoardScene, paint: Paint) {
    spawn_board_inner(parent, board, paint, true);
}

/// Pinned boards share their origin with tracks and overlays; their parent reserves overflow.
pub(super) fn spawn_board_at_origin(
    parent: &mut ChildSpawnerCommands,
    board: &BoardScene,
    paint: Paint,
) {
    spawn_board_inner(parent, board, paint, false);
}

fn spawn_board_inner(
    parent: &mut ChildSpawnerCommands,
    board: &BoardScene,
    paint: Paint,
    reserve: bool,
) {
    let bounds = board.bounds();
    parent
        .spawn((
            Node {
                width: px(board.layout.width),
                height: px(board.layout.height),
                flex_shrink: 0.0,
                margin: if reserve {
                    UiRect {
                        left: px((-bounds.x).max(0.0)),
                        top: px((-bounds.y).max(0.0)),
                        right: px((bounds.x + bounds.w - board.layout.width).max(0.0)),
                        bottom: px((bounds.y + bounds.h - board.layout.height).max(0.0)),
                    }
                } else {
                    UiRect::ZERO
                },
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|area| {
            let id = board.layout.board;
            for (order, element) in board.elements.iter().enumerate() {
                if let Some(rect) = board.rect(element) {
                    let motion = paint.changes.of(id, order);
                    let pivot = board.pivot(element);
                    spawn_element(area, element, rect, order, paint.art, motion, pivot);
                }
            }
            // Pieces that left shrink away where they were.
            for (element, rect) in paint.changes.gone_from(id) {
                let ghost = Element {
                    click: None,
                    hint: String::new(),
                    ..element.clone()
                };
                spawn_element(
                    area,
                    &ghost,
                    *rect,
                    0,
                    paint.art,
                    Some(Motion::Vanish),
                    board.pivot(element),
                );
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
    pivot: Option<(f32, f32)>,
) {
    let pivot = pivot.map_or(Vec2::ZERO, |(x, y)| {
        Vec2::new(x - rect.w / 2.0, y - rect.h / 2.0)
    });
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
        super::animate::resting(element.turn, pivot),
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
        let animate = Animate::new(motion, element.turn).with_pivot(pivot);
        node.insert((animate.start(), animate));
    }
}

fn image_node(key: ArtKey, handle: Handle<Image>, tint: Color) -> ImageNode {
    let image = ImageNode::new(handle).with_color(tint);
    if matches!(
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
        ArtKey::Runway => {
            node.with_children(draw_runway);
        }
        ArtKey::MainLight(on) => {
            node.with_children(|parent| draw_main_light(parent, on));
        }
        _ => {}
    }
}

fn draw_runway(parent: &mut ChildSpawnerCommands) {
    for top in [15.0, 40.0, 65.0] {
        parent.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: percent(48),
                top: percent(top),
                width: percent(4),
                height: percent(15),
                ..default()
            },
            BackgroundColor(Color::WHITE),
            Pickable::IGNORE,
        ));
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
    use crate::ui::asset_paths::IdKind;
    use crate::ui::layout::Layout;

    #[test]
    fn uncalibrated_track_remains_available_to_editor_but_not_gameplay()
    -> Result<(), Box<dyn std::error::Error>> {
        let png: &[u8] = &[
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1,
            8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 248, 255,
            255, 255, 127, 0, 9, 251, 3, 253, 42, 134, 227, 138, 0, 0, 0, 0, 73, 69, 78, 68, 174,
            66, 96, 130,
        ];
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!(".glide-raw-track-{}-{nonce}", std::process::id()));
        std::fs::create_dir_all(root.join("default"))?;
        std::fs::write(root.join("default").join("route.png"), png)?;
        let mut skin =
            Skin::parse(&crate::ui::skin::TINY_TRACK_SKIN.replace("pitch: 0.5", "pitch: 0.3"))?;
        skin.add_id(IdKind::Approach, "raw".into(), "route.png".into());
        let (art, diagnostics) = SkinArt::from_layers(
            &root,
            vec![("default", skin.clone())],
            &mut Assets::<Image>::default(),
        );
        assert_eq!(diagnostics.len(), 1);
        let key = art
            .skin
            .id_key(IdKind::Approach, "raw")
            .ok_or("missing raw track")?;
        assert!(art.image(key).is_some());
        assert!(
            crate::ui::skin::SkinLayout(&art.skin)
                .approach_art("raw")
                .is_none()
        );
        let rect = skin.preview_rect(
            &art.skin,
            key,
            crate::ui::layout::Rect::new(0.0, 0.0, 0.0, 0.0),
        );
        assert!(rect.w > 0.0 && rect.h > 0.0);
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn component_sizes_override_per_kind_without_images() -> Result<(), String> {
        use crate::ui::skin::ComponentKind;
        let default = Skin::parse(
            "Skin(version: 6, component_sizes: [(Trainee, (15, 20)), (FuelLeak, (20, 25))])",
        )?;
        let custom = Skin::parse("Skin(version: 6, component_sizes: [(Trainee, (10, 10))])")?;
        let (art, diagnostics) = SkinArt::from_layers(
            std::path::Path::new(""),
            vec![("default", default), ("custom", custom)],
            &mut Assets::<Image>::default(),
        );
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        assert_eq!(
            art.skin.component_size(ComponentKind::Trainee),
            (10.0, 10.0)
        );
        assert_eq!(
            art.skin.component_size(ComponentKind::FuelLeak),
            (20.0, 25.0)
        );
        assert_eq!(art.skin.component_size(ComponentKind::Focus), (30.0, 30.0));
        Ok(())
    }

    #[test]
    fn generated_frame_leaves_track_openings_nonblocking() -> Result<(), String> {
        let mut app = App::new();
        app.add_systems(Startup, |mut commands: Commands| {
            commands
                .spawn(Node::default())
                .with_children(draw_track_frame);
        });
        app.update();
        let world = app.world_mut();
        let mut query = world.query::<(&Node, &Pickable)>();
        let parts: Vec<_> = query.iter(world).collect();
        assert_eq!(parts.len(), 5);
        assert!(
            parts
                .iter()
                .all(|(_, pickable)| !pickable.should_block_lower)
        );
        let middle = parts
            .iter()
            .find(|(node, _)| node.left == px(TRACK_ROUTE_X + 124.0))
            .ok_or("missing frame between openings")?;
        assert_eq!(middle.0.width, px(TRACK_DESCENT_X - TRACK_ROUTE_X - 124.0));
        Ok(())
    }

    #[test]
    fn missing_die_art_shows_its_value() -> Result<(), String> {
        use crate::ui::art::Anchor;
        use crate::ui::layout::Rect;

        let mut skin = Skin::parse("Skin(version: 6)")?;
        skin.art.push(ArtDef {
            key: ArtKey::Die(Seat::Captain, 4),
            file: "missing.png".to_owned(),
            label: false,
        });
        let art = SkinArt {
            skin,
            images: Vec::new(),
        };
        let mut app = App::new();
        app.add_systems(Startup, move |mut commands: Commands| {
            let die = Element {
                art: ArtKey::Die(Seat::Captain, 4),
                label: "4".to_owned(),
                look: Look::Idle,
                at: Anchor::HandDie(0),
                click: None,
                turn: 0.0,
                scale: 1.0,
                size: None,
                hint: String::new(),
            };
            commands.spawn(Node::default()).with_children(|parent| {
                spawn_element(
                    parent,
                    &die,
                    Rect::new(0.0, 0.0, 40.0, 40.0),
                    0,
                    &art,
                    None,
                    None,
                );
            });
        });
        app.update();
        let world = app.world_mut();
        let mut text = world.query::<&Text>();
        assert!(text.iter(world).any(|text| text.0 == "4"));
        Ok(())
    }

    #[test]
    fn generated_runway_has_nonblocking_centre_markings() {
        let mut app = App::new();
        app.add_systems(Startup, |mut commands: Commands| {
            commands.spawn(Node::default()).with_children(draw_runway);
        });
        app.update();
        let world = app.world_mut();
        let mut query = world.query::<(&Node, &BackgroundColor, &Pickable)>();
        let markings: Vec<_> = query.iter(world).collect();
        assert_eq!(markings.len(), 3);
        for (node, color, pickable) in markings {
            assert_eq!(node.left, percent(48));
            assert_eq!(node.width, percent(4));
            assert_eq!(color.0, Color::WHITE);
            assert!(!pickable.should_block_lower);
        }
    }

    #[test]
    #[ignore = "requires separately distributed artwork in GLIDE_PATH_TEST_ASSETS"]
    fn external_default_skin_images_decode() -> Result<(), Box<dyn std::error::Error>> {
        let root = std::env::var_os("GLIDE_PATH_TEST_ASSETS")
            .ok_or("GLIDE_PATH_TEST_ASSETS must name the assets root")?;
        let root = std::path::Path::new(&root);
        let (_, diagnostics) = Skin::read(root, "default")?.ok_or("missing default skin")?;
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let skin = Skin::load(root)?;
        for board in [
            Board::Main,
            Board::Fuel,
            Board::Trainee,
            Board::Icy,
            Board::Faults,
            Board::Wind,
        ] {
            assert!(
                skin.art(ArtKey::Plate(board)).is_some(),
                "missing {board:?} image"
            );
            assert!(skin.plate(board).is_some(), "missing {board:?} geometry");
        }
        let expected = skin.art.len();
        assert!(expected > 100, "default skin is missing or incomplete");
        let loaded = SkinArt::new(skin, root, &mut Assets::<Image>::default());
        assert_eq!(
            loaded
                .skin
                .art
                .iter()
                .filter(|art| !matches!(art.key, ArtKey::BoardArtwork(_)))
                .count(),
            expected,
            "some images did not decode"
        );
        assert_eq!(loaded.skin.board_candidates.len(), 6);
        assert!(loaded.image(ArtKey::Penguin).is_some());
        let catalogue = glide_path_rules::Catalogue::load_official(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../data"
        ))?;
        let layout = crate::ui::skin::SkinLayout(&loaded.skin);
        let mut count = 0;
        let mut profiles = std::collections::BTreeSet::new();
        for info in catalogue.scenarios() {
            if !crate::ui::skin::is_fictional_scenario(&info.id) {
                let scenario = catalogue.scenario(&info.id)?;
                profiles.insert(scenario.descent.id.clone());
                assert!(
                    layout.approach_for(&scenario.route).is_some(),
                    "invalid route geometry for {}",
                    info.id
                );
                assert!(
                    layout.altitude_art(&scenario.descent).is_some(),
                    "invalid altitude geometry for {}",
                    info.id
                );
                let route = layout.route_for(&scenario.route, &scenario.id);
                let descent = layout.descent(&scenario.descent);
                for index in 0..scenario.route.segments.len() {
                    assert!(route.get(crate::ui::art::Anchor::Segment(index)).is_some());
                }
                for index in 0..scenario.descent.steps.len() {
                    assert!(descent.get(crate::ui::art::Anchor::Step(index)).is_some());
                    assert!(
                        descent
                            .get(crate::ui::art::Anchor::StepRetry(index))
                            .is_some()
                    );
                }
                assert!(
                    loaded
                        .skin
                        .id_key(IdKind::Approach, &scenario.route.id)
                        .is_some(),
                    "{}",
                    info.id
                );
                assert!(
                    loaded.skin.id_key(IdKind::Scenario, &scenario.id).is_some(),
                    "{}",
                    info.id
                );
                assert!(
                    loaded
                        .skin
                        .id_key(IdKind::Altitude, &scenario.descent.id)
                        .is_some(),
                    "{}",
                    info.id
                );
                count += 1;
            }
        }
        assert_eq!(count, 55);
        assert_eq!(profiles.len(), 6);
        Ok(())
    }

    #[test]
    fn undecodable_art_is_removed_before_building_scenes() -> Result<(), Box<dyn std::error::Error>>
    {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("glide-path-images-{}-{unique}", std::process::id()));
        let directory = root.join("default");
        std::fs::create_dir_all(directory.join("pieces").join("tokens"))?;
        let png: &[u8] = &[
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1,
            8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 248, 255,
            255, 255, 127, 0, 9, 251, 3, 253, 42, 134, 227, 138, 0, 0, 0, 0, 73, 69, 78, 68, 174,
            66, 96, 130,
        ];
        std::fs::write(directory.join("pieces/tokens/retry.png"), png)?;
        std::fs::write(directory.join("pieces/tokens/traffic.png"), b"not a PNG")?;
        std::fs::write(directory.join("skin.ron"), "Skin(version: 6)")?;
        let skin = Skin::load(&root)?;
        let art = SkinArt::new(skin, &root, &mut Assets::<Image>::default());
        assert!(art.skin.art(ArtKey::Retry).is_some());
        assert!(art.skin.art(ArtKey::Traffic).is_none());
        std::fs::remove_dir_all(&root)?;
        Ok(())
    }

    #[test]
    fn id_layers_override_only_the_matching_decoded_image() -> Result<(), Box<dyn std::error::Error>>
    {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("glide-path-layer-{}-{unique}", std::process::id()));
        for name in ["default", "custom"] {
            std::fs::create_dir_all(root.join(name))?;
        }
        let black: &[u8] = &[
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1,
            8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 96, 96, 96,
            248, 15, 0, 1, 4, 1, 0, 95, 229, 195, 75, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
        ];
        let white: &[u8] = &[
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1,
            8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 13, 73, 68, 65, 84, 120, 156, 99, 248, 255,
            255, 255, 127, 0, 9, 251, 3, 253, 42, 134, 227, 138, 0, 0, 0, 0, 73, 69, 78, 68, 174,
            66, 96, 130,
        ];
        std::fs::write(root.join("default").join("route.png"), black)?;
        std::fs::write(root.join("default").join("scenario.png"), black)?;
        std::fs::write(root.join("custom").join("route.png"), white)?;
        std::fs::write(root.join("custom").join("scenario.png"), b"broken")?;
        let mut default = Skin::parse(crate::ui::skin::TINY_TRACK_SKIN)?;
        default.add_id(IdKind::Approach, "same".into(), "route.png".into());
        default.add_id(IdKind::Scenario, "same".into(), "scenario.png".into());
        let mut custom = Skin::parse(crate::ui::skin::TINY_TRACK_SKIN)?;
        custom.add_id(IdKind::Scenario, "same".into(), "scenario.png".into());
        custom.add_id(IdKind::Approach, "same".into(), "route.png".into());
        let mut images = Assets::<Image>::default();
        let (art, errors) = SkinArt::from_layers(
            &root,
            vec![("default", default.clone()), ("custom", custom)],
            &mut images,
        );
        assert_eq!(errors.len(), 1);
        let pixels = |kind| -> Result<Vec<u8>, Box<dyn std::error::Error>> {
            let key = art.skin.id_key(kind, "same").ok_or("missing id")?;
            let (handle, _) = art.image(key).ok_or("missing handle")?;
            Ok(images
                .get(&handle)
                .ok_or("missing image")?
                .data
                .clone()
                .ok_or("missing pixels")?)
        };
        assert_eq!(pixels(IdKind::Approach)?, [255, 255, 255, 255]);
        assert_eq!(pixels(IdKind::Scenario)?, [0, 0, 0, 255]);

        check_track_layer_geometry(&root, default, &mut images)?;
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    fn check_track_layer_geometry(
        root: &std::path::Path,
        default: Skin,
        images: &mut Assets<Image>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let three_rows = crate::ui::skin::TINY_TRACK_SKIN
            .replace("pitch: 0.5", "pitch: 0.33333334")
            .replace("(0, 0, 1, 0.5)", "(0, 0, 1, 0.33333334)");
        let mut custom = Skin::parse(&three_rows)?;
        custom.add_id(IdKind::Approach, "same".into(), "route.png".into());
        let (art, errors) = SkinArt::from_layers(
            root,
            vec![("default", default.clone()), ("custom", custom)],
            images,
        );
        assert!(errors.is_empty(), "{errors:?}");
        let mut route = glide_path_rules::Catalogue::load_official(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../data"
        ))?
        .scenario("S00")?
        .route;
        route.id = "same".into();
        route.segments.truncate(2);
        let fallback = crate::ui::skin::SkinLayout(&art.skin)
            .approach_for(&route)
            .ok_or("fallback")?;
        let scenario = glide_path_rules::Catalogue::load_official(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../data"
        ))?
        .scenario("S00")?;
        let mut view = tabletop_core::Engine::<glide_path_rules::GlidePath>::new(scenario, 3)?
            .0
            .view(Seat::Captain);
        view.route = route.clone();
        let warnings = art.skin.live_diagnostics(&view);
        assert!(
            warnings.iter().any(|message| message.contains("custom")
                && message.contains("route.png")
                && message.contains("same")),
            "{warnings:?}"
        );
        assert_eq!(
            images
                .get(&art.image(fallback).ok_or("fallback image")?.0)
                .ok_or("image")?
                .data
                .as_deref(),
            Some(&[0, 0, 0, 255][..])
        );
        route
            .segments
            .push(route.segments.first().ok_or("segment")?.clone());
        let selected = crate::ui::skin::SkinLayout(&art.skin)
            .approach_for(&route)
            .ok_or("selected")?;
        view.route = route.clone();
        assert_eq!(art.skin.live_diagnostics(&view), Vec::<String>::new());
        assert_eq!(
            images
                .get(&art.image(selected).ok_or("selected image")?.0)
                .ok_or("image")?
                .data
                .as_deref(),
            Some(&[255, 255, 255, 255][..])
        );

        let mut invalid = Skin::parse("Skin(version: 6)")?;
        invalid.add_id(IdKind::Approach, "same".into(), "route.png".into());
        let (art, errors) = SkinArt::from_layers(
            root,
            vec![("default", default), ("custom", invalid)],
            images,
        );
        assert!(
            errors
                .iter()
                .any(|e| e.contains("custom") && e.contains("track geometry"))
        );
        route.segments.truncate(2);
        assert!(
            crate::ui::skin::SkinLayout(&art.skin)
                .approach_for(&route)
                .is_some()
        );
        Ok(())
    }

    #[test]
    fn approach_art_stretches_to_the_track_space_geometry() {
        let track = image_node(ArtKey::ApproachTrack(1), Handle::default(), Color::WHITE);
        assert_eq!(track.image_mode, NodeImageMode::Stretch);
        let header = image_node(ArtKey::ScenarioArtwork(1), Handle::default(), Color::WHITE);
        assert_eq!(header.image_mode, NodeImageMode::Stretch);
    }
}
