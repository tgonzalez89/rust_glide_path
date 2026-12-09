//! Drawing a board scene: each element as a node at its anchor, hand-drawn if the skin has an
//! image for its key, else code-drawn.
//!
//! [`code_drawn`] is the exhaustive `match` that gives every [`ArtKey`] a look, so a new key
//! does not compile without one. The skin replaces these looks key by key.

use bevy::color::Mix;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::LineHeight;
use bevy::ui_widgets::Button;
use glide_path_rules::{AbilityId, ModuleTag, Seat, Tier, Weather};

use super::state::{Hint, UiAction};
use super::widgets::HoverColors;
use super::{ACCENT, DIM_TEXT, TEXT_COLOR, artwork};
use crate::ui::art::{Anchor, ArtKey, Board, Zone};
use crate::ui::layout::{
    CARD_DISPLAY_HEIGHT, CARD_DISPLAY_WIDTH, TRACK_DESCENT_X, TRACK_FRAME_HEIGHT,
    TRACK_FRAME_WIDTH, TRACK_ROUTE_X,
};
use crate::ui::motion::{Changes, Motion};
use crate::ui::scene::{BoardScene, Click, Element, Look};
use crate::ui::skin::{ArtDef, Skin, TrackImage};

use super::animate::Animate;

/// Anchor outlines (F3).
const ANCHOR_OUTLINE: Color = Color::srgb(1.0, 0.25, 0.85);

/// The skin, with its successfully decoded images.
#[derive(Resource, Clone)]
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
    let geometry = skin.image_geometry(*kind, id, image.width(), image.height())?;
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

fn remember_raw_track(
    _art: &ArtDef,
    _skin: &Skin,
    combined: &mut Skin,
    image: &Image,
    key: ArtKey,
) {
    if matches!(key, ArtKey::ApproachTrack(_) | ArtKey::AltitudeTrack(_))
        && let (Ok(width), Ok(height)) =
            (u16::try_from(image.width()), u16::try_from(image.height()))
    {
        let width = f32::from(width);
        combined
            .raw_track_sizes
            .push((key, (width, f32::from(height))));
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

fn recalibrate_inherited_tracks(
    skin: &Skin,
    combined: &mut Skin,
    images: &mut Vec<(ArtKey, Handle<Image>)>,
    name: &str,
    diagnostics: &mut Vec<String>,
) {
    use crate::ui::skin::track::Kind;
    for (key, (width, height)) in combined.raw_track_sizes.clone() {
        let (kind, index) = match key {
            ArtKey::ApproachTrack(index) => (Kind::Approach, index),
            ArtKey::AltitudeTrack(index) => (Kind::Altitude, index),
            _ => continue,
        };
        let Some((id_kind, id)) = combined.ids.get(index).cloned() else {
            continue;
        };
        if skin.id_key(id_kind, &id).is_some() {
            continue;
        }
        if !skin.track_layouts.iter().any(|def| def.kind() == kind) {
            continue;
        }
        match skin.track_definition(kind, &id).and_then(|def| def.image_size(width, height)?.with_profile(&id)) {
            Ok(geometry) => {
                let Some(mut art) = combined.art(key).cloned() else {
                    diagnostics.push(format!("{name}: missing inherited {kind:?} artwork for {id}"));
                    continue;
                };
                let Some((_, handle)) = images.iter().find(|(candidate, _)| *candidate == key).cloned() else {
                    diagnostics.push(format!("{name}: missing inherited {kind:?} image for {id}"));
                    continue;
                };
                let new_key = id_kind.key(combined.ids.len());
                combined.ids.push((id_kind, id));
                art.key = new_key;
                combined.art.push(art);
                images.push((new_key, handle));
                combined.raw_track_sizes.push((new_key, (width, height)));
                combined.track_images.push((new_key, geometry));
                combined.track_sources.push((new_key, name.to_owned()));
            }
            Err(error) => diagnostics.push(format!("{name}: calibration for inherited {kind:?} {id}: {error}; retaining lower-layer calibration")),
        }
    }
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
        let mut art = Self {
            skin: Skin::default(),
            images: Vec::new(),
        };
        let mut diagnostics = Vec::new();
        for (name, skin) in layers {
            if skin.ability_title.is_some() {
                art.skin.ability_title = skin.ability_title;
            }
            for (ability, card) in &skin.ability_cards {
                art.skin.ability_cards.retain(|(id, _)| id != ability);
                art.skin.ability_cards.push((*ability, *card));
            }
            for (kind, width) in &skin.track_widths {
                art.skin
                    .track_widths
                    .retain(|(candidate, _)| candidate != kind);
                art.skin.track_widths.push((*kind, *width));
            }
            for (kind, size) in &skin.component_sizes {
                art.skin
                    .component_sizes
                    .retain(|(candidate, _)| candidate != kind);
                art.skin.component_sizes.push((*kind, *size));
            }
            recalibrate_inherited_tracks(
                &skin,
                &mut art.skin,
                &mut art.images,
                name,
                &mut diagnostics,
            );
            for entry in &skin.art {
                art.add_image(root, name, &skin, entry, assets, &mut diagnostics);
            }
        }
        (art, diagnostics)
    }

    fn add_image(
        &mut self,
        root: &std::path::Path,
        name: &str,
        source_skin: &Skin,
        entry: &ArtDef,
        assets: &mut Assets<Image>,
        diagnostics: &mut Vec<String>,
    ) {
        use bevy::asset::RenderAssetUsages;
        use bevy::image::{CompressedImageFormats, ImageSampler, ImageType};

        let path = root.join(name).join(&entry.file);
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
            Err(error) => {
                diagnostics.push(format!("{name}: cannot read {}: {error}", path.display()));
                return;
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
                diagnostics.push(format!("{name}: cannot decode {}: {error}", path.display()));
                return;
            }
        };
        let mut resolved = entry.clone();
        let (key, geometry, header) = match resolve_id(entry, source_skin, &mut self.skin, &image) {
            Ok(resolved) => resolved,
            Err(error) => {
                diagnostics.push(format!("{name}: {}: {error}", path.display()));
                let Some(key) = raw_track_key(entry, source_skin, &mut self.skin) else {
                    return;
                };
                (key, None, None)
            }
        };
        resolved.key = key;
        remember_raw_track(entry, source_skin, &mut self.skin, &image, key);
        self.skin
            .track_images
            .retain(|(candidate, _)| *candidate != key);
        self.skin.headers.retain(|(candidate, _)| *candidate != key);
        if let Some(geometry) = geometry {
            self.skin.track_images.push((key, geometry));
        }
        if let Some(header) = header {
            self.skin.headers.push((key, header));
        }
        self.skin.art.retain(|art| art.key != resolved.key);
        self.images
            .retain(|(image_key, _)| *image_key != resolved.key);
        let handle = assets.add(image);
        self.images.push((resolved.key, handle.clone()));
        if let ArtKey::Plate(board) = resolved.key {
            self.skin.plates.retain(|plate| plate.board != board);
            if let Some(plate) = source_skin.plates.iter().find(|plate| plate.board == board) {
                if crate::ui::skin::is_illustrated_board(board) {
                    let key = ArtKey::BoardArtwork(self.skin.board_candidates.len());
                    let mut candidate = resolved.clone();
                    candidate.key = key;
                    self.skin
                        .board_candidates
                        .push((name.to_owned(), key, plate.clone()));
                    self.skin.art.push(candidate);
                    self.images.push((key, handle.clone()));
                }
                self.skin.plates.push(plate.clone());
            }
        }
        if matches!(
            resolved.key,
            ArtKey::ApproachTrack(_) | ArtKey::AltitudeTrack(_)
        ) {
            self.skin
                .track_sources
                .push((resolved.key, name.to_owned()));
        }
        self.skin.art.push(resolved);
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
    TopCentreUnpadded,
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

    fn content(self) -> Node {
        let (justify_content, align_items, padding) = match self.place {
            Place::Centre => (JustifyContent::Center, AlignItems::Center, px(0)),
            Place::TopLeft => (JustifyContent::FlexStart, AlignItems::FlexStart, px(4)),
            Place::TopCentre => (JustifyContent::Center, AlignItems::FlexStart, px(10)),
            Place::TopCentreUnpadded => (JustifyContent::Center, AlignItems::FlexStart, px(0)),
            Place::Left => (JustifyContent::FlexStart, AlignItems::Center, px(0)),
        };
        Node {
            justify_content,
            align_items,
            padding: UiRect::all(padding),
            ..default()
        }
    }

    fn node(self, rect: crate::ui::layout::Rect, border_width: f32) -> Node {
        Node {
            position_type: PositionType::Absolute,
            left: px(rect.x),
            top: px(rect.y),
            width: px(rect.w),
            height: px(rect.h),
            border: UiRect::all(px(border_width)),
            border_radius: BorderRadius::all(px(self.radius)),
            ..self.content()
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
        ArtKey::BoardArtwork(_) | ArtKey::Plate(_) => Style::plate(PLATE, 12.0),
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
        ArtKey::BrakeCover => Style::piece(LIGHT_OFF, Color::NONE, 0.0, 0.0),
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
            font: 15.0,
            radius: 6.0,
            place: Place::TopLeft,
        },
        ArtKey::Badge(tag) => Style::piece(module_color(tag), DARK_TEXT, 14.0, 4.0),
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
        ArtKey::CardTitle => Style::piece(Color::NONE, Color::WHITE, 28.0, 0.0),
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
        font: 21.0,
        radius: 0.0,
        place: Place::TopCentreUnpadded,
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
                if id == Board::Instruments && element.art == ArtKey::Readout {
                    continue;
                }
                if let Some(rect) = board.rect(element) {
                    let motion = paint.changes.of(id, order);
                    let card_font = if let Anchor::CardDescription(index)
                    | Anchor::CardTitle(index) = element.at
                    {
                        board.elements.iter().find_map(|candidate| {
                            match (candidate.at, candidate.art) {
                                (Anchor::Card(n), ArtKey::Ability(ability)) if n == index => {
                                    board.layout.get(Anchor::Card(n)).map(|card| {
                                        (if matches!(element.at, Anchor::CardTitle(_)) {
                                            paint.art.skin.ability_title().font
                                        } else {
                                            paint.art.skin.ability_card(ability).font
                                        }) * card.w
                                            / CARD_DISPLAY_WIDTH
                                    })
                                }
                                _ => None,
                            }
                        })
                    } else {
                        None
                    };
                    spawn_element(area, element, rect, order, paint.art, motion, card_font);
                }
            }
            // Pieces that left shrink away where they were.
            for (element, rect) in paint.changes.gone_from(id) {
                if id == Board::Instruments && element.art == ArtKey::Readout {
                    continue;
                }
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
                    None,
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
    card_font: Option<f32>,
) {
    let mut style = code_drawn(element.art);
    if matches!(element.at, Anchor::ModuleReadout(_)) {
        style.font = 15.0;
    }
    match element.art {
        ArtKey::CardTitle | ArtKey::CardDescription => {
            style.font = card_font.unwrap_or(style.font);
        }
        _ => {}
    }
    let image = art.image(element.art);
    let (fill, border, width) = match element.look {
        Look::Idle => (style.fill, Color::NONE, 0.0),
        Look::Playable => (style.fill, ACCENT, 3.0),
        Look::Selected => (style.fill, SELECTED, 3.0),
        Look::Disabled => (
            if matches!(element.art, ArtKey::MainSlot(_)) {
                PLATE
            } else {
                let alpha = if matches!(element.art, ArtKey::Ability(_)) {
                    0.75
                } else {
                    0.3
                };
                style.fill.with_alpha(style.fill.alpha() * alpha)
            },
            Color::NONE,
            0.0,
        ),
    };
    let mut node = if let Some((handle, _)) = &image {
        let (node, mut image, transform) =
            artwork::bundle(element.art, handle.clone(), rect, element.turn);
        if element.look == Look::Disabled {
            let alpha = if matches!(element.art, ArtKey::Ability(_)) {
                0.75
            } else {
                0.35
            };
            image.color = Color::WHITE.with_alpha(alpha);
        }
        parent.spawn((node, image, transform, BackgroundColor(Color::NONE)))
    } else {
        parent.spawn((
            style.node(rect, width),
            BackgroundColor(fill),
            BorderColor::all(border),
            UiTransform::from_rotation(Rot2::degrees(element.turn)),
        ))
    };
    if image.is_some() && width > 0.0 {
        node.insert(Outline::new(px(width), px(0), border));
    }
    let shows_text = image.as_ref().is_none_or(|(_, label)| *label);
    if shows_text && !matches!(element.art, ArtKey::Ability(_)) {
        draw_label(&mut node, element, style, image.is_some());
    }
    if image.is_none() {
        code_details(&mut node, element.art, &art.skin);
    }
    let hover = if matches!(element.art, ArtKey::CardTitle | ArtKey::CardDescription) {
        HoverColors {
            idle: Color::NONE,
            hover: Color::NONE,
        }
    } else if image.is_some() {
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

pub(super) fn spawn_sample(
    parent: &mut ChildSpawnerCommands,
    art: &SkinArt,
    key: ArtKey,
    rect: crate::ui::layout::Rect,
    turn: f32,
) {
    let label = match key {
        ArtKey::Die(_, value) | ArtKey::TraineeToken(value) | ArtKey::TrafficFace(value) => {
            value.to_string()
        }
        ArtKey::Retry => "R".into(),
        ArtKey::Focus => "F".into(),
        _ => String::new(),
    };
    let element = Element {
        art: key,
        label,
        look: Look::Idle,
        at: Anchor::Board,
        click: None,
        turn,
        scale: 1.0,
        size: None,
        hint: String::new(),
    };
    spawn_element(parent, &element, rect, 0, art, None, None);
}

fn draw_label(node: &mut EntityCommands, element: &Element, style: Style, illustrated: bool) {
    let text = code_text(element);
    if text.is_empty() {
        return;
    }
    let layout = TextLayout::justify(match style.place {
        Place::Centre | Place::TopCentre | Place::TopCentreUnpadded => Justify::Center,
        Place::TopLeft | Place::Left => Justify::Left,
    });
    let layout = if element.art == ArtKey::CardTitle {
        layout.with_no_wrap()
    } else {
        layout
    };
    let label = (
        Text::new(text),
        TextFont::from_font_size(style.font),
        TextColor(if element.look == Look::Disabled {
            let alpha = if matches!(element.art, ArtKey::CardTitle | ArtKey::CardDescription) {
                0.8
            } else {
                0.35
            };
            style.text.with_alpha(alpha)
        } else {
            style.text
        }),
        layout,
        LineHeight::RelativeToFont(if element.art == ArtKey::CardDescription {
            1.0
        } else {
            1.2
        }),
        // The text never hides what is under it from the pointer.
        Pickable::IGNORE,
    );
    if illustrated {
        node.with_children(|parent| {
            parent
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        width: percent(100),
                        height: percent(100),
                        ..style.content()
                    },
                    Pickable::IGNORE,
                ))
                .with_child(label);
        });
    } else {
        node.with_child(label);
    }
}

fn code_details(node: &mut EntityCommands, art: ArtKey, skin: &Skin) {
    match art {
        ArtKey::Ability(ability) => {
            node.with_children(|card| {
                card.spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: percent(4),
                        top: percent(23),
                        width: percent(92),
                        height: percent(70),
                        border_radius: BorderRadius::all(px(5.0)),
                        ..default()
                    },
                    BackgroundColor(Color::srgb(0.94, 0.94, 0.92)),
                    Pickable::IGNORE,
                ));
                if ability == AbilityId::WorkingTogether {
                    let layout = skin.ability_card(ability);
                    for ((x, y), color) in [
                        (layout.captain, CAPTAIN),
                        (layout.first_officer, FIRST_OFFICER),
                    ] {
                        card.spawn((
                            Node {
                                position_type: PositionType::Absolute,
                                left: percent(x / CARD_DISPLAY_WIDTH * 100.0 - 8.8),
                                top: percent(y / CARD_DISPLAY_HEIGHT * 100.0 - 13.35),
                                width: percent(17.6),
                                height: percent(26.7),
                                border: UiRect::all(px(2.0)),
                                border_radius: BorderRadius::all(px(6.0)),
                                ..default()
                            },
                            BorderColor::all(color),
                            Pickable::IGNORE,
                        ));
                    }
                }
            });
        }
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
            right: px(4.0),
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
            Click::Focus => UiAction::SelectFocus,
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
    use crate::ui::art::Anchor;
    use crate::ui::asset_paths::IdKind;
    use crate::ui::layout::{Layout, Rect};

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "The test exercises Bevy layout and source image retention across zoom changes"
    )]
    fn zoom_uses_original_image_and_relayouts_text() -> Result<(), String> {
        use super::super::board_view::{PreviewScale, apply_preview_scale};
        use bevy::app::{HierarchyPropagatePlugin, PropagateSet, TaskPoolPlugin};
        use bevy::asset::RenderAssetUsages;
        use bevy::camera::{ComputedCameraValues, RenderTargetInfo, Viewport};
        use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
        use bevy::text::{FontCx, RemSize, ScaleCx, TextPipeline};
        use bevy::ui::{
            ComputedUiRenderTargetInfo, ComputedUiTargetCamera, sync_font_size_to_em_size,
            ui_layout_system, ui_surface::UiSurface, update::propagate_ui_target_cameras,
        };

        let mut app = App::new();
        app.add_plugins((
            TaskPoolPlugin::default(),
            HierarchyPropagatePlugin::<ComputedUiTargetCamera>::new(PostUpdate),
            HierarchyPropagatePlugin::<ComputedUiRenderTargetInfo>::new(PostUpdate),
        ))
        .init_resource::<UiScale>()
        .init_resource::<UiSurface>()
        .init_resource::<TextPipeline>()
        .init_resource::<FontCx>()
        .init_resource::<RemSize>()
        .init_resource::<ScaleCx>()
        .init_resource::<Assets<Image>>()
        .add_systems(Update, apply_preview_scale)
        .add_systems(
            PostUpdate,
            (
                ApplyDeferred,
                propagate_ui_target_cameras,
                sync_font_size_to_em_size,
                ui_layout_system,
            )
                .chain(),
        )
        .configure_sets(
            PostUpdate,
            PropagateSet::<ComputedUiTargetCamera>::default()
                .after(propagate_ui_target_cameras)
                .before(ui_layout_system),
        )
        .configure_sets(
            PostUpdate,
            PropagateSet::<ComputedUiRenderTargetInfo>::default()
                .after(propagate_ui_target_cameras)
                .before(ui_layout_system),
        );
        let target = UVec2::new(500, 500);
        app.world_mut().spawn((
            Camera2d,
            Camera {
                computed: ComputedCameraValues {
                    target_info: Some(RenderTargetInfo {
                        physical_size: target,
                        scale_factor: 1.0,
                    }),
                    ..default()
                },
                viewport: Some(Viewport {
                    physical_size: target,
                    ..default()
                }),
                ..default()
            },
        ));
        let image = Image::new_fill(
            Extent3d {
                width: 100,
                height: 100,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            &[32, 96, 224, 255],
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        );
        let original = image.data.clone();
        let handle = app.world_mut().resource_mut::<Assets<Image>>().add(image);
        let key = ArtKey::Die(Seat::Captain, 4);
        let mut skin = Skin::default();
        skin.art.push(ArtDef {
            key,
            file: "unused.png".into(),
            label: true,
        });
        let art = SkinArt {
            skin,
            images: vec![(key, handle.clone())],
        };
        let root = app
            .world_mut()
            .spawn((
                Node {
                    width: px(500),
                    height: px(500),
                    ..default()
                },
                PreviewScale(1.0),
            ))
            .id();
        let mut queue = bevy::ecs::world::CommandQueue::default();
        Commands::new(&mut queue, app.world())
            .entity(root)
            .with_children(|parent| {
                spawn_sample(parent, &art, key, Rect::new(0.0, 0.0, 40.0, 40.0), 0.0);
            });
        queue.apply(app.world_mut());
        app.update();
        let (image_node, initial_font) = {
            let world = app.world_mut();
            let (entity, node, transform, image_node) = world
                .query::<(Entity, &ComputedNode, &UiTransform, &ImageNode)>()
                .single(world)
                .map_err(|error| error.to_string())?;
            assert_eq!(node.size(), Vec2::splat(40.0));
            assert_eq!(transform.scale, Vec2::ONE);
            assert_eq!(image_node.image, handle);
            let font = world
                .query::<&TextFont>()
                .single(world)
                .map_err(|error| error.to_string())?
                .font_size;
            (entity, font)
        };
        app.world_mut()
            .get_mut::<PreviewScale>(root)
            .ok_or("preview")?
            .0 = 3.0;
        app.update();
        let world = app.world_mut();
        assert_eq!(
            world.get::<ComputedNode>(image_node).ok_or("image")?.size(),
            Vec2::splat(120.0)
        );
        assert_eq!(
            world
                .get::<UiTransform>(image_node)
                .ok_or("image transform")?
                .scale,
            Vec2::ONE
        );
        let FontSize::Px(first) = initial_font else {
            return Err("pixel font".into());
        };
        let FontSize::Px(zoomed) = world
            .query::<&TextFont>()
            .single(world)
            .map_err(|error| error.to_string())?
            .font_size
        else {
            return Err("pixel font".into());
        };
        assert!((zoomed - first * 3.0).abs() < 0.01);
        let image = world
            .resource::<Assets<Image>>()
            .get(&handle)
            .ok_or("source image")?;
        assert_eq!((image.width(), image.height()), (100, 100));
        assert_eq!(image.data, original);
        Ok(())
    }

    #[test]
    fn scaled_card_preview_matches_gameplay_geometry_and_fallback_text() -> Result<(), String> {
        fn render(scale: f32) -> App {
            let mut app = App::new();
            let root = app
                .world_mut()
                .spawn((
                    Node::default(),
                    super::super::board_view::PreviewScale(scale),
                ))
                .id();
            let art = SkinArt::new(
                Skin::default(),
                std::path::Path::new(""),
                &mut Assets::<Image>::default(),
            );
            let board = crate::ui::scene::card_preview(
                AbilityId::WorkingTogether,
                &crate::ui::layout::CodeLayout,
            );
            let changes = Changes::default();
            let mut queue = bevy::ecs::world::CommandQueue::default();
            Commands::new(&mut queue, app.world())
                .entity(root)
                .with_children(|parent| {
                    let paint = Paint {
                        art: &art,
                        anchors: false,
                        changes: &changes,
                    };
                    spawn_board(parent, &board, paint);
                });
            queue.apply(app.world_mut());
            app.add_systems(Update, super::super::board_view::apply_preview_scale);
            app.update();
            app
        }

        let mut normal_app = render(1.0);
        let mut zoomed_app = render(2.0);
        let normal = normal_app.world_mut();
        let zoomed = zoomed_app.world_mut();
        let nodes = normal
            .query::<&Node>()
            .iter(normal)
            .skip(1)
            .cloned()
            .collect::<Vec<_>>();
        let scaled = zoomed
            .query::<&Node>()
            .iter(zoomed)
            .skip(1)
            .cloned()
            .collect::<Vec<_>>();
        assert_eq!(nodes.len(), scaled.len());
        for (base, actual) in nodes.iter().zip(&scaled) {
            assert_eq!(super::super::board_view::scaled_node(base, 2.0), *actual);
        }
        let fonts = normal
            .query::<(&Text, &TextFont)>()
            .iter(normal)
            .map(|(text, font)| (text.0.clone(), font.font_size))
            .collect::<Vec<_>>();
        let scaled_fonts = zoomed
            .query::<(&Text, &TextFont)>()
            .iter(zoomed)
            .map(|(text, font)| (text.0.clone(), font.font_size))
            .collect::<Vec<_>>();
        assert!(fonts.iter().any(|(text, _)| text == "3"));
        assert_eq!(fonts.len(), scaled_fonts.len());
        for ((text, font), (scaled_text, scaled_font)) in fonts.iter().zip(&scaled_fonts) {
            assert_eq!(text, scaled_text);
            let (FontSize::Px(size), FontSize::Px(scaled_size)) = (font, scaled_font) else {
                return Err("expected pixel font".into());
            };
            assert!((scaled_size - size * 2.0).abs() < 0.01);
        }
        Ok(())
    }

    fn illustrated_world(key: ArtKey, rect: Rect, look: Look, label: bool) -> World {
        let mut skin = Skin::default();
        skin.art.push(ArtDef {
            key,
            file: "artwork.png".to_owned(),
            label,
        });
        let art = SkinArt {
            skin,
            images: vec![(key, Handle::default())],
        };
        let element = Element {
            art: key,
            label: "Artwork label".to_owned(),
            look,
            at: Anchor::Axis,
            click: Some(Click::Pick(7)),
            turn: 30.0,
            scale: 1.0,
            size: None,
            hint: "Artwork hint".to_owned(),
        };
        let mut world = World::new();
        let root = world.spawn(Node::default()).id();
        let mut queue = bevy::ecs::world::CommandQueue::default();
        Commands::new(&mut queue, &world)
            .entity(root)
            .with_children(|parent| {
                spawn_element(parent, &element, rect, 0, &art, None, None);
            });
        queue.apply(&mut world);
        world
    }

    #[test]
    fn illustrated_geometry_matches_shared_previews_in_every_interaction_state()
    -> Result<(), String> {
        for (key, rect) in [
            (ArtKey::Focus, Rect::new(12.0, 34.0, 38.0, 38.0)),
            (
                ArtKey::Die(Seat::Captain, 4),
                Rect::new(2.0, 3.0, 53.0, 53.0),
            ),
            (
                ArtKey::Plate(Board::Main),
                Rect::new(0.0, 0.0, 607.0, 850.0),
            ),
            (ArtKey::ApproachTrack(0), Rect::new(5.0, 8.0, 173.0, 960.0)),
            (ArtKey::Axis, Rect::new(30.0, 40.0, 254.0, 180.0)),
            (ArtKey::WindPlane, Rect::new(50.0, 60.0, 170.0, 140.0)),
            (
                ArtKey::Plate(Board::Wind),
                Rect::new(5.0, 8.0, 278.0, 276.0),
            ),
        ] {
            for look in [Look::Idle, Look::Playable, Look::Selected, Look::Disabled] {
                let mut world = illustrated_world(key, rect, look, false);
                let mut query = world.query::<(Entity, &Node, &ImageNode, &UiTransform)>();
                let (entity, node, image, transform) =
                    query.single(&world).map_err(|error| error.to_string())?;
                let (preview_node, preview_image, preview_transform) =
                    artwork::bundle(key, Handle::default(), rect, 30.0);
                assert_eq!(node, &preview_node);
                assert_eq!(transform, &preview_transform);
                assert_eq!(transform.translation, Val2::px(0.0, 0.0));
                assert_eq!(transform.rotation, Rot2::degrees(30.0));
                assert_eq!(node.padding, UiRect::ZERO);
                assert_eq!(node.border, UiRect::ZERO);
                assert_eq!(node.border_radius, BorderRadius::ZERO);
                assert_eq!(image.image_mode, preview_image.image_mode);
                assert_eq!(image.visual_box, VisualBox::BorderBox);
                assert_eq!(
                    image.color,
                    Color::WHITE.with_alpha(if look == Look::Disabled { 0.35 } else { 1.0 })
                );
                let outline = world.get::<Outline>(entity);
                let color = match look {
                    Look::Playable => Some(ACCENT),
                    Look::Selected => Some(SELECTED),
                    _ => None,
                };
                assert_eq!(outline.map(|outline| outline.color), color);
                if let Some(outline) = outline {
                    assert_eq!(outline.width, px(3));
                    assert_eq!(outline.offset, px(0));
                }
                assert!(world.get::<Button>(entity).is_some());
                assert!(matches!(
                    world.get::<UiAction>(entity),
                    Some(UiAction::Pick(7))
                ));
                assert_eq!(
                    world.get::<Hint>(entity).ok_or("missing hint")?.text,
                    "Artwork hint"
                );
            }
        }
        Ok(())
    }

    #[test]
    fn illustrated_labels_keep_their_padding_separate_from_artwork() -> Result<(), String> {
        let mut world = illustrated_world(
            ArtKey::Plate(Board::Main),
            Rect::new(0.0, 0.0, 607.0, 850.0),
            Look::Idle,
            true,
        );
        let mut images = world.query_filtered::<&Node, With<ImageNode>>();
        assert_eq!(
            images
                .single(&world)
                .map_err(|error| error.to_string())?
                .padding,
            UiRect::ZERO
        );
        let mut labels = world.query::<(&Text, &ChildOf)>();
        let (text, parent) = labels.single(&world).map_err(|error| error.to_string())?;
        assert_eq!(text.0, "Artwork label");
        let layout = world.get::<Node>(parent.parent()).ok_or("label layout")?;
        assert_eq!(layout.position_type, PositionType::Absolute);
        assert_eq!(layout.padding, UiRect::all(px(4)));
        assert_eq!(layout.justify_content, JustifyContent::FlexStart);
        assert!(
            !world
                .get::<Pickable>(parent.parent())
                .ok_or("picking")?
                .should_block_lower
        );
        Ok(())
    }

    #[test]
    fn used_ability_cards_remain_readable_and_descriptions_are_centered() -> Result<(), String> {
        let mut card = illustrated_world(
            ArtKey::Ability(AbilityId::WorkingTogether),
            Rect::new(0.0, 0.0, CARD_DISPLAY_WIDTH, CARD_DISPLAY_HEIGHT),
            Look::Disabled,
            false,
        );
        let image = card
            .query::<&ImageNode>()
            .single(&card)
            .map_err(|error| error.to_string())?;
        assert_eq!(image.color.alpha(), 0.75);

        let mut description = illustrated_world(
            ArtKey::CardDescription,
            Rect::new(
                0.0,
                0.0,
                CARD_DISPLAY_WIDTH * 0.94,
                CARD_DISPLAY_HEIGHT * 0.76,
            ),
            Look::Disabled,
            true,
        );
        let (font, color, layout, parent) = description
            .query::<(&TextFont, &TextColor, &TextLayout, &ChildOf)>()
            .single(&description)
            .map_err(|error| error.to_string())?;
        assert_eq!(font.font_size, FontSize::Px(21.0));
        assert_eq!(color.0.alpha(), 0.8);
        assert_eq!(layout.justify, Justify::Center);
        assert_ne!(layout.linebreak, LineBreak::NoWrap);
        assert_eq!(
            description
                .get::<Node>(parent.parent())
                .ok_or("description container")?
                .justify_content,
            JustifyContent::Center
        );
        Ok(())
    }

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
            Skin::parse(&crate::ui::skin::TINY_TRACK_SKIN.replace("height: 0.5", "height: 0.6"))?;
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
        let rect = skin.preview_rect(&art.skin, key, Rect::new(0.0, 0.0, 0.0, 0.0));
        assert!(rect.w > 0.0 && rect.h > 0.0);
        std::fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn component_sizes_override_per_kind_without_images() -> Result<(), String> {
        use crate::ui::skin::ComponentKind;
        let default = Skin::parse(
            "Skin(version: 10, component_sizes: [(Trainee, (15, 20)), (FuelLeak, (20, 25))])",
        )?;
        let custom = Skin::parse("Skin(version: 10, component_sizes: [(Trainee, (10, 10))])")?;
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
        let mut skin = Skin::parse("Skin(version: 10)")?;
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
        let mut nodes = world.query::<&Node>();
        let die = nodes
            .iter(world)
            .find(|node| node.width == px(40))
            .ok_or("missing fallback die")?;
        assert_eq!(die.border_radius, BorderRadius::all(px(8)));
        assert_eq!(die.align_items, AlignItems::Center);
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
        crate::ui::skin::editor::Document::open(&root.join("default").join("skin.ron"))?.text()?;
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
                    assert!(route.get(Anchor::Segment(index)).is_some());
                }
                for index in 0..scenario.descent.steps.len() {
                    assert!(descent.get(Anchor::Step(index)).is_some());
                    assert!(descent.get(Anchor::StepRetry(index)).is_some());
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
        std::fs::write(directory.join("skin.ron"), "Skin(version: 10)")?;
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
            .replace("height: 0.5", "height: 0.33333334")
            .replace("(-0.5, 0, 1, 0.5)", "(-0.5, 0, 1, 0.33333334)");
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

        let mut invalid = Skin::parse("Skin(version: 10)")?;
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
        for key in [
            ArtKey::ApproachTrack(1),
            ArtKey::AltitudeTrack(1),
            ArtKey::ScenarioArtwork(1),
            ArtKey::BoardArtwork(1),
            ArtKey::Plate(Board::Main),
            ArtKey::Plate(Board::Wind),
        ] {
            let (_, image, _) = artwork::bundle(
                key,
                Handle::default(),
                Rect::new(0.0, 0.0, 200.0, 300.0),
                0.0,
            );
            assert_eq!(image.image_mode, NodeImageMode::Stretch);
        }
    }
}
