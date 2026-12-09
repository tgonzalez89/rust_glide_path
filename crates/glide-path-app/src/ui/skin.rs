//! Skins: hand-drawn art in place of the code-drawn look, one piece at a time.
//!
//! The conventional asset tree supplies images; `skin.ron` supplies board geometry.
//! Illustrated control and module boards use validated geometry from their own image layer.
//! Track calibration supplies row geometry and attachment regions; other UI is generated.
//!
//! See `docs/gui.md` for the supported asset paths.

use std::path::Path;

use glide_path_rules::{AbilityId, CockpitView, Descent, Panel, Route};
use serde::{Deserialize, Serialize};

use crate::SKIN_VERSION;

#[cfg(feature = "bevy")]
pub(crate) mod editor;
mod geometry;
mod tokens;
pub(crate) mod track;
pub(crate) use geometry::PlateDef;
#[cfg(feature = "bevy")]
pub(crate) use geometry::illustrated as is_illustrated_board;
pub(crate) use tokens::ComponentKind;
pub(crate) use track::TrackImage;

#[cfg(test)]
pub(crate) const TINY_TRACK_SKIN: &str = r"Skin(version: 10, track_layouts: [
    (row: (x: 0.5, bottom: 0, height: 0.5),
     content: Approach(traffic: (-0.5, 0, 1, 0.5))),
    (row: (x: 0.5, bottom: 0, height: 0.14285714),
     content: Altitude(retry: (-0.45, 0.05))),
])";

use super::art::{ArtKey, Board};
use super::asset_paths::{self, IdKind};
use super::layout::{BoardLayout, CardLayout, CardTitleLayout, CodeLayout, Layout, Row};

/// The metadata file in each skin folder.
pub(crate) const SKIN_FILE: &str = "skin.ron";
#[cfg(test)]
pub(crate) fn fixture_skin() -> Result<Skin, String> {
    let mut skin = Skin::parse(include_str!("../../tests/fixtures/board-geometry.ron"))?;
    for key in ArtKey::all() {
        let included = matches!(
            key,
            ArtKey::Plate(
                Board::Main
                    | Board::Fuel
                    | Board::Trainee
                    | Board::Icy
                    | Board::Faults
                    | Board::Wind
            ) | ArtKey::Die(..)
                | ArtKey::TrafficFace(2..=5)
                | ArtKey::TraineeToken(_)
                | ArtKey::Fault(_)
                | ArtKey::Ability(_)
                | ArtKey::Traffic
                | ArtKey::Penguin
                | ArtKey::Retry
                | ArtKey::Focus
                | ArtKey::Blocker
                | ArtKey::FuelLeakMarker
                | ArtKey::FuelMarker
                | ArtKey::BrakeMarker
                | ArtKey::DragMarker(_)
                | ArtKey::Switch
                | ArtKey::Axis
                | ArtKey::WindPlane
        );
        if included && let Some((file, label)) = asset_paths::fixed(key) {
            skin.art.push(ArtDef { key, file, label });
        }
    }
    let catalogue = glide_path_rules::Catalogue::load_official(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../data"
    ))
    .map_err(|error| error.to_string())?;
    for info in catalogue.scenarios() {
        if !is_fictional_scenario(&info.id) {
            let scenario = catalogue
                .scenario(&info.id)
                .map_err(|error| error.to_string())?;
            skin.add_id(IdKind::Approach, scenario.route.id, String::new());
            skin.add_id(IdKind::Scenario, scenario.id, String::new());
        }
    }
    Ok(skin)
}

#[cfg(test)]
pub(crate) fn is_fictional_scenario(id: &str) -> bool {
    id.len() == 3 && id.starts_with('S') && id[1..].bytes().all(|byte| byte.is_ascii_digit())
}

/// An image for an art key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ArtDef {
    pub(crate) key: ArtKey,
    /// The PNG, relative to the skin folder.
    pub(crate) file: String,
    /// Whether the element's text still shows on the image (a die face with pips does not
    /// need its number; a slot's allowed values do).
    pub(crate) label: bool,
}

/// The skin: which art is hand-drawn, and the anchors of hand-drawn plates.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Skin {
    pub(crate) version: u32,
    #[serde(skip)]
    pub(crate) art: Vec<ArtDef>,
    #[serde(skip)]
    pub(crate) ids: Vec<(IdKind, String)>,
    #[serde(skip)]
    invalid_boards: Vec<ArtKey>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) plates: Vec<PlateDef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) component_sizes: Vec<(ComponentKind, (f32, f32))>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) ability_cards: Vec<(AbilityId, CardLayout)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) ability_title: Option<CardTitleLayout>,
    #[serde(skip)]
    pub(crate) inherited_ability_title: Option<CardTitleLayout>,
    #[serde(skip)]
    pub(crate) inherited_ability_cards: Vec<(AbilityId, CardLayout)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) track_widths: Vec<(track::Kind, f32)>,
    #[serde(skip)]
    pub(crate) inherited_track_widths: Vec<(track::Kind, f32)>,
    #[serde(skip)]
    pub(crate) inherited_sizes: Vec<(ComponentKind, (f32, f32))>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) track_layouts: Vec<track::TrackDef>,
    #[serde(skip)]
    pub(crate) track_images: Vec<(ArtKey, TrackImage)>,
    #[serde(skip)]
    pub(crate) raw_track_sizes: Vec<(ArtKey, (f32, f32))>,
    #[serde(skip)]
    pub(crate) headers: Vec<(ArtKey, f32)>,
    #[serde(skip)]
    pub(crate) board_candidates: Vec<(String, ArtKey, PlateDef)>,
    #[serde(skip)]
    pub(crate) track_sources: Vec<(ArtKey, String)>,
}

impl Skin {
    /// Read and check a skin; `Err` says what is wrong.
    #[cfg(test)]
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let skin = Self::parse_raw(text)?;
        skin.check()?;
        Ok(skin)
    }

    fn parse_raw(text: &str) -> Result<Self, String> {
        #[derive(Deserialize)]
        #[serde(rename = "Skin")]
        struct Version {
            version: u32,
        }

        let version: Version = ron::from_str(text).map_err(|e| format!("{SKIN_FILE}: {e}"))?;
        if version.version != SKIN_VERSION {
            return Err(format!(
                "{SKIN_FILE}: unsupported skin version {}; expected {SKIN_VERSION}; use a compatible skin",
                version.version
            ));
        }
        ron::from_str(text).map_err(|e| format!("{SKIN_FILE}: {e}"))
    }

    /// Read one skin, returning `None` when it has no manifest.
    pub(crate) fn read(assets: &Path, name: &str) -> Result<Option<(Self, Vec<String>)>, String> {
        let path = assets.join(name).join(SKIN_FILE);
        Self::read_file(&path)
    }

    pub(crate) fn read_file(path: &Path) -> Result<Option<(Self, Vec<String>)>, String> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(None);
            }
            Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
        };
        Self::parse_raw(&text)
            .map(|skin| {
                let (mut skin, mut diagnostics) = skin.valid_assets();
                let folder = path.parent().unwrap_or(Path::new("."));
                for key in ArtKey::all() {
                    if let Some((file, label)) = asset_paths::fixed(key) {
                        if let ArtKey::Plate(board) = key
                            && geometry::illustrated(board)
                            && !skin.plates.iter().any(|plate| plate.board == board)
                        {
                            if !skin.invalid_boards.contains(&key) {
                                match std::fs::metadata(folder.join(&file)) {
                                    Ok(_) => diagnostics
                                        .push(format!("{board:?}: {file} requires board geometry")),
                                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                                    Err(error) => {
                                        diagnostics.push(format!("cannot inspect {file}: {error}"));
                                    }
                                }
                            }
                            continue;
                        }
                        if !skin.invalid_boards.contains(&key) {
                            skin.art.push(ArtDef { key, file, label });
                        }
                    }
                }
                skin.discover_ids(folder, &mut diagnostics);
                let diagnostics = diagnostics
                    .into_iter()
                    .map(|error| format!("{}: {error}", path.display()))
                    .collect();
                Some((skin, diagnostics))
            })
            .map_err(|error| format!("{}: {error}", path.display()))
    }

    #[cfg(test)]
    pub(crate) fn load(assets: &Path) -> Result<Self, String> {
        let mut skin = Self::read(assets, "default")?.map_or_else(Self::default, |(skin, _)| skin);
        skin.art.retain(|art| {
            let file = assets.join("default").join(&art.file);
            file.is_file()
        });
        skin.retain_available_plates();
        Ok(skin)
    }

    #[cfg(test)]
    pub(crate) fn retain_available_plates(&mut self) {
        self.plates.retain(|plate| {
            self.art
                .iter()
                .any(|art| art.key == ArtKey::Plate(plate.board))
        });
    }

    fn check(&self) -> Result<(), String> {
        tokens::check(&self.component_sizes)?;
        self.check_ability_cards()?;
        if let Some(title) = self.ability_title {
            title.check()?;
        }
        self.check_track_widths()?;
        for (n, plate) in self.plates.iter().enumerate() {
            let name = format!("{SKIN_FILE}: the {:?} plate", plate.board);
            if self
                .plates
                .iter()
                .skip(n + 1)
                .any(|p| p.board == plate.board)
            {
                return Err(format!("{name} is listed twice"));
            }

            plate.check().map_err(|error| format!("{name}: {error}"))?;
        }
        for (index, definition) in self.track_layouts.iter().enumerate() {
            if self
                .track_layouts
                .iter()
                .skip(index + 1)
                .any(|other| other.kind() == definition.kind())
            {
                return Err(format!(
                    "{SKIN_FILE}: duplicate {:?} track family geometry",
                    definition.kind()
                ));
            }
            definition.check()?;
        }
        Ok(())
    }

    fn check_ability_cards(&self) -> Result<(), String> {
        for (index, (ability, card)) in self.ability_cards.iter().enumerate() {
            if self
                .ability_cards
                .iter()
                .skip(index + 1)
                .any(|(other, _)| other == ability)
            {
                return Err(format!("duplicate ability card {ability:?}"));
            }
            card.check()
                .map_err(|error| format!("{ability:?}: {error}"))?;
        }
        Ok(())
    }

    pub(crate) fn ability_card(&self, ability: AbilityId) -> CardLayout {
        self.ability_cards
            .iter()
            .chain(&self.inherited_ability_cards)
            .find_map(|(id, card)| (*id == ability).then_some(*card))
            .unwrap_or_else(|| CardLayout::for_ability(ability))
    }

    pub(crate) fn ability_title(&self) -> CardTitleLayout {
        self.ability_title
            .or(self.inherited_ability_title)
            .unwrap_or_default()
    }

    fn check_track_widths(&self) -> Result<(), String> {
        for (i, (kind, width)) in self.track_widths.iter().enumerate() {
            if !width.is_finite()
                || *width <= 0.0
                || self
                    .track_widths
                    .iter()
                    .skip(i + 1)
                    .any(|(other, _)| other == kind)
            {
                return Err("track widths must be positive, finite and unique per family".into());
            }
        }
        Ok(())
    }

    /// Validate each supplied image and its plate together so other assets remain usable.
    fn valid_assets(self) -> (Self, Vec<String>) {
        let mut valid = Self {
            version: self.version,
            track_layouts: self.track_layouts.clone(),
            ..Self::default()
        };
        let mut diagnostics = Vec::new();
        match self.check_track_widths() {
            Ok(()) => valid.track_widths.clone_from(&self.track_widths),
            Err(error) => diagnostics.push(error),
        }
        match tokens::check(&self.component_sizes) {
            Ok(()) => valid.component_sizes.clone_from(&self.component_sizes),
            Err(error) => diagnostics.push(error),
        }
        match self.check_ability_cards() {
            Ok(()) => valid.ability_cards.clone_from(&self.ability_cards),
            Err(error) => diagnostics.push(error),
        }
        if let Some(title) = self.ability_title {
            match title.check() {
                Ok(()) => valid.ability_title = Some(title),
                Err(error) => diagnostics.push(error),
            }
        }
        for plate in &self.plates {
            if valid.invalid_boards.contains(&ArtKey::Plate(plate.board)) {
                continue;
            }
            let plates = self
                .plates
                .iter()
                .filter(|p| p.board == plate.board)
                .cloned()
                .collect();
            let candidate = Self {
                version: self.version,
                plates,
                ..Self::default()
            };
            match candidate.check() {
                Ok(()) => valid.plates.extend(candidate.plates),
                Err(error) => {
                    valid.invalid_boards.push(ArtKey::Plate(plate.board));
                    diagnostics.push(error);
                }
            }
        }
        (valid, diagnostics)
    }

    pub(crate) fn component_size(&self, kind: ComponentKind) -> (f32, f32) {
        if let Some(track) = kind.track() {
            let width = self.track_width(track, 173.0);
            return (width, width);
        }
        self.component_sizes
            .iter()
            .find(|(candidate, _)| *candidate == kind)
            .or_else(|| {
                self.inherited_sizes
                    .iter()
                    .find(|(candidate, _)| *candidate == kind)
            })
            .map_or_else(
                || {
                    let factor = self
                        .plates
                        .iter()
                        .find(|plate| plate.board == Board::Main)
                        .map_or(1.0, |plate| self.board_size(Board::Main).0 / plate.width);
                    let (w, h) = match kind {
                        ComponentKind::Die | ComponentKind::Blocker | ComponentKind::FuelLeak => {
                            (60.0, 60.0)
                        }

                        ComponentKind::Trainee => (40.0, 40.0),
                        ComponentKind::Focus | ComponentKind::Retry | ComponentKind::Traffic => {
                            (30.0, 30.0)
                        }
                        ComponentKind::Fault => (138.0, 73.0),
                        ComponentKind::PlaneMarker => (18.0, 26.0),
                        ComponentKind::Fuel => (29.0, 40.0),
                        ComponentKind::Switch => (26.0, 26.0),
                        ComponentKind::Axis => (254.0, 254.0),
                        ComponentKind::WindPlane => (170.0, 170.0),
                        ComponentKind::Board(board) => return self.board_size(board),
                        ComponentKind::AbilityCard => (100.0, 150.0),
                        ComponentKind::ScenarioHeader => (173.0, 35.0),
                        ComponentKind::ApproachTrack | ComponentKind::AltitudeTrack => {
                            (173.0, 96.0)
                        }
                    };
                    (w * factor, h * factor)
                },
                |(_, size)| *size,
            )
    }

    pub(crate) fn track_width(&self, kind: track::Kind, fallback: f32) -> f32 {
        self.track_widths
            .iter()
            .chain(&self.inherited_track_widths)
            .find(|(candidate, _)| *candidate == kind)
            .map_or(fallback, |(_, width)| *width)
    }

    pub(crate) fn component_rect(
        &self,
        art: ArtKey,
        rect: super::layout::Rect,
    ) -> super::layout::Rect {
        let kind = match art {
            ArtKey::Slot(_) | ArtKey::MainSlot(_) => Some(ComponentKind::Die),
            _ => ComponentKind::of(art),
        };
        let Some(kind) = kind else {
            return rect;
        };
        if matches!(
            kind,
            ComponentKind::ApproachTrack | ComponentKind::AltitudeTrack | ComponentKind::Board(_)
        ) {
            return rect;
        }
        if self.plates.iter().all(|plate| plate.board != Board::Main)
            && self
                .component_sizes
                .iter()
                .all(|(candidate, _)| *candidate != kind)
            && self
                .inherited_sizes
                .iter()
                .all(|(candidate, _)| *candidate != kind)
        {
            return rect;
        }
        let (w, h) = self.component_size(kind);
        super::layout::Rect::new(
            rect.x + (rect.w - w) / 2.0,
            rect.y + (rect.h - h) / 2.0,
            w,
            h,
        )
    }

    pub(crate) fn board_size(&self, board: Board) -> (f32, f32) {
        self.component_sizes
            .iter()
            .find(|(kind, _)| *kind == ComponentKind::Board(board))
            .or_else(|| {
                self.inherited_sizes
                    .iter()
                    .find(|(kind, _)| *kind == ComponentKind::Board(board))
            })
            .map(|(_, size)| *size)
            .or_else(|| {
                self.plates
                    .iter()
                    .find(|p| p.board == board)
                    .map(|p| (p.width, p.height))
            })
            .unwrap_or((1.0, 1.0))
    }

    #[cfg(feature = "bevy")]
    pub(crate) fn local_component_rect(
        &self,
        board: Board,
        art: ArtKey,
        rect: super::layout::Rect,
    ) -> super::layout::Rect {
        let Some(plate) = self.plates.iter().find(|p| p.board == board) else {
            return self.component_rect(art, rect);
        };
        let (w, h) = self.board_size(board);
        let world = super::layout::Rect::new(
            rect.x * w / plate.width,
            rect.y * h / plate.height,
            rect.w * w / plate.width,
            rect.h * h / plate.height,
        );
        let resolved = self.component_rect(art, world);
        super::layout::Rect::new(
            resolved.x * plate.width / w,
            resolved.y * plate.height / h,
            resolved.w * plate.width / w,
            resolved.h * plate.height / h,
        )
    }

    #[cfg(feature = "bevy")]
    pub(crate) fn preview_rect(
        &self,
        source: &Self,
        art: ArtKey,
        rect: super::layout::Rect,
    ) -> super::layout::Rect {
        if let Some(kind @ (ComponentKind::ApproachTrack | ComponentKind::AltitudeTrack)) =
            ComponentKind::of(art)
            && let Some(track) = source.track_image(art)
            && let Some(height) = track.image_height()
        {
            let original_width = track.family_size().0;
            let width = kind.track().map_or(original_width, |kind| {
                self.track_width(kind, original_width)
            });
            let height = height * width / original_width;
            return super::layout::Rect::new(
                rect.x + (rect.w - width) / 2.0,
                rect.y + (rect.h - height) / 2.0,
                width,
                height,
            );
        }
        if let Some(kind @ (ComponentKind::ApproachTrack | ComponentKind::AltitudeTrack)) =
            ComponentKind::of(art)
            && let Some((_, (image_width, image_height))) =
                source.raw_track_sizes.iter().find(|(key, _)| *key == art)
        {
            let width = kind
                .track()
                .map_or(*image_width, |kind| self.track_width(kind, *image_width));
            let height = image_height * width / image_width;
            return super::layout::Rect::new(
                rect.x + (rect.w - width) / 2.0,
                rect.y + (rect.h - height) / 2.0,
                width,
                height,
            );
        }
        if let Some(ComponentKind::Board(board)) = ComponentKind::of(art) {
            let (width, height) = self.board_size(board);
            super::layout::Rect::new(
                rect.x + (rect.w - width) / 2.0,
                rect.y + (rect.h - height) / 2.0,
                width,
                height,
            )
        } else {
            self.component_rect(art, rect)
        }
    }

    fn discover_ids(&mut self, root: &Path, diagnostics: &mut Vec<String>) {
        for kind in IdKind::ALL {
            let directory = root.join(kind.directory());
            let entries = match std::fs::read_dir(&directory) {
                Ok(entries) => entries,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => {
                    diagnostics.push(format!("cannot list {}: {error}", directory.display()));
                    continue;
                }
            };
            let mut names = Vec::new();
            for entry in entries {
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(error) => {
                        diagnostics.push(format!("cannot list {}: {error}", directory.display()));
                        continue;
                    }
                };
                let name = entry.file_name();
                let Some(name) = name.to_str() else {
                    diagnostics.push(format!("invalid filename in {}", directory.display()));
                    continue;
                };
                if !Path::new(name)
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
                {
                    continue;
                }
                names.push(name.to_owned());
            }
            names.sort();
            let mut found = Vec::new();
            for name in &names {
                if collides_case_insensitively(&names, name) {
                    diagnostics.push(format!(
                        "{}: case-colliding artwork filename {name:?}",
                        directory.display()
                    ));
                    continue;
                }
                match asset_paths::filename_id(name) {
                    Ok(id) => found.push((id, format!("{}/{name}", kind.directory()))),
                    Err(error) => diagnostics.push(format!("{}: {error}", directory.display())),
                }
            }
            found.sort();
            for (id, file) in found {
                self.add_id(kind, id, file);
            }
        }
    }

    pub(crate) fn add_id(&mut self, kind: IdKind, id: String, file: String) {
        #[cfg(test)]
        let geometry = track::Kind::from_id(kind)
            .and_then(|track_kind| self.track_definition(track_kind, &id).ok())
            .map(track::TrackDef::fixture_image);
        let index = self.ids.len();
        self.ids.push((kind, id));
        self.art.push(ArtDef {
            key: kind.key(index),
            file,
            label: false,
        });
        #[cfg(test)]
        if let Some(geometry) = geometry {
            self.track_images.push((kind.key(index), geometry));
        } else if kind == IdKind::Scenario {
            self.headers.push((kind.key(index), 35.0 / 173.0));
        }
    }

    pub(crate) fn track_definition(
        &self,
        kind: track::Kind,
        id: &str,
    ) -> Result<&track::TrackDef, String> {
        let candidates = self
            .track_layouts
            .iter()
            .filter(|d| d.kind() == kind)
            .collect::<Vec<_>>();
        let [definition] = candidates.as_slice() else {
            return Err(format!(
                "{kind:?} {id:?}: missing or duplicate track geometry"
            ));
        };
        definition.check()?;
        Ok(definition)
    }

    pub(crate) fn image_geometry(
        &self,
        kind: IdKind,
        id: &str,
        width: u32,
        height: u32,
    ) -> Result<Option<TrackImage>, String> {
        let Some(kind) = track::Kind::from_id(kind) else {
            return Ok(None);
        };
        self.track_definition(kind, id)?
            .image(width, height, id)
            .map(Some)
    }

    pub(crate) fn track_image(&self, key: ArtKey) -> Option<&TrackImage> {
        self.track_images
            .iter()
            .find(|(candidate, _)| *candidate == key)
            .map(|(_, geometry)| geometry)
    }

    pub(crate) fn id_key(&self, kind: IdKind, id: &str) -> Option<ArtKey> {
        let index = self
            .ids
            .iter()
            .rposition(|(candidate, name)| *candidate == kind && name == id)?;
        let key = kind.key(index);
        self.art(key).map(|_| key)
    }

    fn matching_track(
        &self,
        kind: IdKind,
        id: &str,
        compatible: impl Fn(&TrackImage) -> bool,
    ) -> Option<ArtKey> {
        self.ids
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, (candidate, name))| *candidate == kind && name == id)
            .map(|(index, _)| kind.key(index))
            .find(|key| self.art(*key).is_some() && self.track_image(*key).is_some_and(&compatible))
    }

    /// The image for `key`, if the skin has one.
    pub(crate) fn art(&self, key: ArtKey) -> Option<&ArtDef> {
        self.art.iter().find(|art| art.key == key)
    }

    /// The hand-drawn plate of `board`, if the skin has one.
    #[cfg(test)]
    pub(crate) fn plate(&self, board: Board) -> Option<BoardLayout> {
        self.plates
            .iter()
            .find(|plate| plate.board == board)
            .map(PlateDef::layout)
    }

    #[cfg(feature = "bevy")]
    pub(crate) fn live_diagnostics(&self, view: &CockpitView) -> Vec<String> {
        let layout = SkinLayout(self);
        let mut messages = Vec::new();
        let main = layout.illustrated(Board::Main, view);
        for board in [
            Board::Main,
            Board::Fuel,
            Board::Trainee,
            Board::Icy,
            Board::Faults,
            Board::Wind,
        ] {
            let active = match board {
                Board::Main => true,
                Board::Fuel => view.modules.fuel.is_some(),
                Board::Trainee => view.modules.trainee.is_some(),
                Board::Icy => view.modules.icy.is_some(),
                Board::Faults => view.modules.faults.is_some(),
                Board::Wind => view.modules.wind.is_some(),
                _ => false,
            };
            if !active || (board != Board::Main && main.is_none()) {
                continue;
            }
            for (name, key, plate) in self
                .board_candidates
                .iter()
                .rev()
                .filter(|(_, _, p)| p.board == board)
            {
                let compatible = plate.for_view(view).is_some();
                if compatible {
                    break;
                }
                if let Some(art) = self.art(*key) {
                    messages.push(format!(
                        "{name}: {} is incompatible with the current view; using fallback",
                        art.file
                    ));
                }
            }
        }
        for (kind, id) in [
            (IdKind::Approach, view.route.id.as_str()),
            (IdKind::Altitude, view.descent.id.as_str()),
        ] {
            for (index, _) in self
                .ids
                .iter()
                .enumerate()
                .rev()
                .filter(|(_, (k, name))| *k == kind && name == id)
            {
                let key = kind.key(index);
                let Some(track) = self.track_image(key) else {
                    continue;
                };
                let compatible = match kind {
                    IdKind::Approach => track.supports(view.route.segments.len()),
                    IdKind::Altitude => track.supports_profile(&view.descent),
                    IdKind::Scenario => true,
                };
                if compatible {
                    break;
                }
                if let (Some(art), Some((_, name))) = (
                    self.art(key),
                    self.track_sources
                        .iter()
                        .find(|(candidate, _)| *candidate == key),
                ) {
                    messages.push(format!(
                        "{name}: {} ({id}) is incompatible with the current track; using fallback",
                        art.file
                    ));
                }
            }
        }
        messages
    }
}

fn collides_case_insensitively(names: &[String], name: &str) -> bool {
    let name = name.to_lowercase();
    names
        .iter()
        .filter(|other| other.to_lowercase() == name)
        .count()
        > 1
}

#[cfg(feature = "bevy")]
/// Locate the assets root, giving explicit configuration precedence.
pub(crate) fn assets_root(argument: Option<&Path>) -> Result<std::path::PathBuf, String> {
    let exe =
        std::env::current_exe().map_err(|error| format!("cannot locate executable: {error}"))?;
    let cwd = std::env::current_dir()
        .map_err(|error| format!("cannot locate current directory: {error}"))?;
    select_assets_root(argument, &exe, &cwd)
}

#[cfg(feature = "bevy")]
fn select_assets_root(
    argument: Option<&Path>,
    exe: &Path,
    cwd: &Path,
) -> Result<std::path::PathBuf, String> {
    if let Some(dir) = argument {
        let dir = if dir.is_absolute() {
            dir.to_path_buf()
        } else {
            cwd.join(dir)
        };
        std::fs::read_dir(&dir).map_err(|error| {
            format!(
                "--assets-dir: cannot read assets directory {}: {error}",
                dir.display()
            )
        })?;
        return Ok(dir);
    }
    let parent = exe.parent().ok_or("executable has no parent directory")?;
    Ok(parent.join("assets"))
}

/// Anchors from the skin's plates where they cover the board, else from the code layout.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SkinLayout<'a>(pub(crate) &'a Skin);

impl SkinLayout<'_> {
    fn sized_slots(self, mut layout: BoardLayout) -> BoardLayout {
        if let Some((_, base)) = layout.anchors().iter().find(|(anchor, _)| {
            matches!(
                anchor,
                super::art::Anchor::Slot(_) | super::art::Anchor::HandDie(_)
            )
        }) {
            let rect = self.0.component_rect(ArtKey::Slot(None), *base);
            layout.scale(rect.w / base.w, rect.h / base.h);
        }
        layout
    }

    fn illustrated(self, board: Board, view: &CockpitView) -> Option<BoardLayout> {
        if self
            .0
            .board_candidates
            .iter()
            .any(|(_, _, plate)| plate.board == board)
        {
            return self
                .0
                .board_candidates
                .iter()
                .rev()
                .filter(|(_, _, plate)| plate.board == board)
                .find_map(|(_, key, plate)| {
                    let mut layout = plate.for_view(view)?;
                    let (w, h) = self.0.board_size(board);
                    layout.scale(w / layout.width, h / layout.height);
                    layout.artwork = Some(*key);
                    Some(layout)
                });
        }
        self.0.art(ArtKey::Plate(board))?;
        let mut layout = self
            .0
            .plates
            .iter()
            .find(|p| p.board == board)?
            .for_view(view)?;
        let (w, h) = self.0.board_size(board);
        layout.scale(w / layout.width, h / layout.height);
        layout.artwork = Some(ArtKey::Plate(board));
        Some(layout)
    }

    fn traffic(self, mut layout: BoardLayout, route: &Route) -> BoardLayout {
        let art = match route.traffic_marker {
            glide_path_rules::TrafficMarker::Airplane => ArtKey::Traffic,
            glide_path_rules::TrafficMarker::Penguin => ArtKey::Penguin,
        };
        let rect = self
            .0
            .component_rect(art, super::layout::Rect::new(0.0, 0.0, 12.0, 12.0));
        super::layout::place_traffic(&mut layout, route, (rect.w, rect.h));
        layout
    }
}

impl Layout for SkinLayout<'_> {
    fn ability_title(&self) -> CardTitleLayout {
        self.0.ability_title()
    }
    fn ability_card(&self, ability: AbilityId) -> CardLayout {
        self.0.ability_card(ability)
    }
    fn component_rect(&self, art: ArtKey, rect: super::layout::Rect) -> super::layout::Rect {
        self.0.component_rect(art, rect)
    }
    fn main(&self, view: &CockpitView) -> Option<BoardLayout> {
        self.illustrated(Board::Main, view)
    }
    fn module_board(&self, board: Board, view: &CockpitView) -> Option<BoardLayout> {
        self.illustrated(board, view)
    }
    fn track_frame(&self) -> BoardLayout {
        CodeLayout.track_frame()
    }

    fn route(&self, route: &Route) -> BoardLayout {
        self.route_for(route, "")
    }
    fn route_for(&self, route: &Route, scenario: &str) -> BoardLayout {
        let header = self.scenario_art(scenario).and_then(|key| {
            self.0
                .headers
                .iter()
                .find(|(candidate, _)| *candidate == key)
                .map(|(_, ratio)| *ratio)
        });
        let key = self.approach_for(route);
        if let Some((track, mut layout)) =
            key.and_then(|key| self.0.track_image(key))
                .and_then(|track| {
                    track
                        .route(route, header.unwrap_or(48.0 / 124.0))
                        .map(|layout| (track, layout))
                })
        {
            let old_w = track.family_size().0;
            let scale = self.0.track_width(track::Kind::Approach, old_w) / old_w;
            layout.scale(scale, scale);
            return self.traffic(layout, route);
        }
        let mut code = CodeLayout.route(route);
        if let Some(ratio) = header
            && let Some(track) = code.get(super::art::Anchor::ApproachArtwork)
        {
            let height = track.w * ratio;
            let shift = (height - track.y).max(0.0);
            code.shift_content_down(shift);
            code.replace(
                super::art::Anchor::ScenarioArtwork,
                super::layout::Rect::new(track.x, track.y + shift - height, track.w, height),
            );
        }
        self.traffic(code, route)
    }
    fn approach_art(&self, id: &str) -> Option<ArtKey> {
        let key = self.0.id_key(IdKind::Approach, id)?;
        self.0.track_image(key)?;
        Some(key)
    }
    fn approach_for(&self, route: &Route) -> Option<ArtKey> {
        self.0.matching_track(IdKind::Approach, &route.id, |track| {
            track.supports(route.segments.len())
        })
    }
    fn scenario_art(&self, id: &str) -> Option<ArtKey> {
        self.0.id_key(IdKind::Scenario, id)
    }
    fn route_overview(&self, route: &Route) -> BoardLayout {
        self.traffic(CodeLayout.route_overview(route), route)
    }

    fn descent(&self, descent: &Descent) -> BoardLayout {
        if let Some((track, mut layout)) = self
            .altitude_art(descent)
            .and_then(|key| self.0.track_image(key))
            .and_then(|track| track.descent(descent).map(|layout| (track, layout)))
        {
            let old_w = track.family_size().0;
            let scale = self.0.track_width(track::Kind::Altitude, old_w) / old_w;
            layout.scale(scale, scale);
            return layout;
        }
        CodeLayout.descent(descent)
    }

    fn altitude_art(&self, descent: &Descent) -> Option<ArtKey> {
        self.0
            .matching_track(IdKind::Altitude, &descent.id, |track| {
                track.supports_profile(descent)
            })
    }

    fn panel(&self, panel: &Panel) -> BoardLayout {
        self.sized_slots(CodeLayout.panel(panel))
    }

    fn hand(&self, dice: usize) -> BoardLayout {
        self.sized_slots(CodeLayout.hand(dice))
    }

    fn instruments(&self, focus: usize, retry: usize) -> BoardLayout {
        CodeLayout.instruments(focus, retry)
    }

    fn modules(&self, rows: &[Row]) -> BoardLayout {
        let layout = CodeLayout.modules(rows);
        let Some(base) = layout.get(super::art::Anchor::Card(0)) else {
            return layout;
        };
        let rect = self
            .0
            .component_rect(ArtKey::Ability(AbilityId::Adaptation), base);
        CodeLayout::modules_with_card_size(rows, Some((rect.w, rect.h)))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use glide_path_rules::{Action, Catalogue, GlidePath, Seat};
    use tabletop_core::Engine;
    use tabletop_core::choice::ActionTree;

    use super::*;
    use crate::ui::art::Anchor;
    use crate::ui::scene::{self, Input, Scene};

    #[test]
    fn component_size_validation_reports_duplicates_and_invalid_dimensions() -> Result<(), String> {
        let skin = Skin::parse("Skin(version: 10)")?;
        for sizes in [
            vec![(ComponentKind::Trainee, (0.0, 1.0))],
            vec![(ComponentKind::FuelLeak, (1.0, -1.0))],
            vec![(ComponentKind::Focus, (f32::NAN, 1.0))],
            vec![(ComponentKind::Retry, (1.0, f32::INFINITY))],
            vec![
                (ComponentKind::Trainee, (1.0, 1.0)),
                (ComponentKind::Trainee, (2.0, 2.0)),
            ],
        ] {
            let invalid = Skin {
                component_sizes: sizes,
                ..skin.clone()
            };
            assert!(invalid.check().is_err());
            let (valid, diagnostics) = invalid.valid_assets();
            assert_eq!(diagnostics.len(), 1);
            assert!(
                valid.component_sizes.is_empty(),
                "{:?}",
                valid.component_sizes
            );
        }
        Ok(())
    }

    #[test]
    fn illustrated_traffic_uses_stable_capacity_cells() -> Result<(), String> {
        let skin = Skin::parse(TINY_TRACK_SKIN)?;
        let track = skin
            .track_definition(track::Kind::Approach, "custom")?
            .fixture_image();
        let catalogue =
            Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
                .map_err(|error| error.to_string())?;
        let mut route = catalogue
            .scenario("S00")
            .map_err(|error| error.to_string())?
            .route;
        let mut previous = Vec::new();
        for tokens in 1_u8..=12 {
            route.segments.first_mut().ok_or("segment")?.traffic = tokens;
            let mut layout = track.route(&route, 0.0).ok_or("route layout")?;
            super::super::layout::place_traffic(&mut layout, &route, (0.1, 0.1));
            let region = layout
                .get(Anchor::SegmentTraffic(0))
                .ok_or("traffic region")?;
            let pieces = (0..usize::from(tokens))
                .map(|k| layout.get(Anchor::SegmentTrafficPiece(0, k)).ok_or("token"))
                .collect::<Result<Vec<_>, _>>()?;
            assert!(pieces.iter().all(|rect| rect.inside(&region)));
            if tokens % 4 != 1 {
                assert_eq!(pieces.get(..previous.len()), Some(previous.as_slice()));
            }
            previous = pieces;
        }
        Ok(())
    }

    #[test]
    fn track_geometry_is_family_only_and_rejects_bad_dimensions() -> Result<(), String> {
        let text = TINY_TRACK_SKIN.replace("height: 0.5", "height: 0.33333334");
        let skin = Skin::parse(&text)?;
        assert!(
            skin.image_geometry(IdKind::Approach, "special", 1, 1)?
                .ok_or("special")?
                .supports(3)
        );
        assert!(
            skin.image_geometry(IdKind::Approach, "other", 1, 1)?
                .ok_or("shared")?
                .supports(3)
        );
        let legacy = text.replace("row: (x: 0.5", "id: Some(\"special\"), row: (x: 0.5");
        assert!(Skin::parse(&legacy).is_err());
        let bad = text.replace("height: 0.33333334", "height: 0");
        let skin = Skin::parse_raw(&bad)?;
        assert!(
            skin.image_geometry(IdKind::Approach, "special", 1, 1)
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn custom_profile_accepts_optional_printed_steps() -> Result<(), String> {
        let text = r#"Skin(version: 10, track_layouts: [
          (row: (x: 0.5, bottom: 0, height: 0.5),
           content: Altitude(retry: (-0.45, 0.05),
           profiles: [(id: "custom", steps: [
             (altitude: 6000, first: Captain),
             (altitude: 0, first: FirstOfficer),
           ])])),
        ])"#;
        let skin = Skin::parse(text)?;
        let track = skin
            .image_geometry(IdKind::Altitude, "custom", 1, 1)?
            .ok_or("track")?;
        let mut descent =
            Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
                .map_err(|e| e.to_string())?
                .scenario("S00")
                .map_err(|e| e.to_string())?
                .descent;
        descent.steps.truncate(2);
        let first = descent.steps.first_mut().ok_or("first step")?;
        first.altitude = 6000;
        first.first = Seat::Captain;
        first.weather.clear();
        let ground = descent.steps.get_mut(1).ok_or("ground")?;
        ground.altitude = 0;
        ground.first = Seat::FirstOfficer;
        ground.weather.clear();
        assert!(track.supports_profile(&descent));
        descent.steps.first_mut().ok_or("step")?.retry = false;
        assert!(track.supports_profile(&descent));
        descent
            .steps
            .first_mut()
            .ok_or("step")?
            .weather
            .push(glide_path_rules::Weather::Turbulence);
        assert!(!track.supports_profile(&descent));
        let mut missing = skin.clone();
        if let track::Content::Altitude { profiles, .. } =
            &mut missing.track_layouts.first_mut().ok_or("track")?.content
        {
            profiles.clear();
        }
        let track = missing
            .image_geometry(IdKind::Altitude, "custom", 1, 1)?
            .ok_or("track")?;
        assert!(track.supports_profile(&descent));
        Ok(())
    }

    fn bundled() -> Result<Skin, String> {
        fixture_skin()
    }

    #[cfg(feature = "bevy")]
    #[test]
    fn assets_roots_use_argument_or_executable_and_report_invalid_paths() -> Result<(), String> {
        let cwd = Path::new(env!("CARGO_MANIFEST_DIR"));
        let exe = cwd.join("bin").join("example.exe");
        let valid = cwd.join("src");
        let file = cwd.join("src").join("main.rs");
        let missing = file.join("missing");
        let root = select_assets_root(Some(Path::new("src")), &exe, cwd)?;
        assert_eq!(root, valid);
        assert_eq!(select_assets_root(Some(&valid), &exe, cwd)?, valid);
        for invalid in [&missing, &file] {
            let error = select_assets_root(Some(invalid), &exe, cwd)
                .err()
                .ok_or("accepted invalid --assets-dir")?;
            assert!(error.contains("--assets-dir"), "{error}");
            assert!(error.contains(&invalid.display().to_string()), "{error}");
        }

        assert_eq!(
            select_assets_root(None, &exe, cwd)?,
            cwd.join("bin").join("assets")
        );
        Ok(())
    }

    #[cfg(feature = "bevy")]
    #[test]
    fn default_assets_root_is_beside_executable() -> Result<(), String> {
        let exe = std::env::current_exe()
            .map_err(|error| format!("cannot locate executable: {error}"))?;
        let parent = exe.parent().ok_or("executable has no parent directory")?;
        if std::env::var_os("GLIDE_PATH_ASSETS_TEST_CHILD").is_some() {
            assert_eq!(assets_root(None)?, parent.join("assets"));
        } else {
            let output = std::process::Command::new(&exe)
                .args([
                    "--exact",
                    "ui::skin::tests::default_assets_root_is_beside_executable",
                ])
                .env("GLIDE_PATH_ASSETS_TEST_CHILD", "1")
                .env("GLIDE_PATH_ASSETS", parent.join("ignored-assets-override"))
                .output()
                .map_err(|error| format!("cannot run asset root test: {error}"))?;
            assert!(
                output.status.success()
                    && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
                "asset root test failed:\n{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
        Ok(())
    }

    #[test]
    fn case_colliding_filenames_are_rejected() {
        let names = vec!["YUL.png".to_owned(), "yul.PNG".to_owned()];
        assert!(collides_case_insensitively(&names, "YUL.png"));
        assert!(!collides_case_insensitively(&names, "HND-1.png"));
    }

    #[test]
    fn a_missing_image_does_not_discard_other_art() -> Result<(), Box<dyn std::error::Error>> {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("glide-path-skin-{}-{unique}", std::process::id()));
        let skin_dir = root.join("default");
        std::fs::create_dir_all(&skin_dir)?;
        std::fs::create_dir_all(skin_dir.join("pieces").join("tokens"))?;
        std::fs::write(
            skin_dir.join("pieces").join("tokens").join("retry.png"),
            b"fixture",
        )?;
        std::fs::write(skin_dir.join("skin.ron"), "Skin(version: 10)")?;
        let skin = Skin::load(&root)?;
        assert!(skin.art(ArtKey::Retry).is_some());
        assert!(skin.art(ArtKey::Traffic).is_none());
        std::fs::remove_file(skin_dir.join("pieces").join("tokens").join("retry.png"))?;
        std::fs::remove_dir(skin_dir.join("pieces").join("tokens"))?;
        std::fs::remove_dir(skin_dir.join("pieces"))?;
        std::fs::remove_file(skin_dir.join("skin.ron"))?;
        std::fs::remove_dir(&skin_dir)?;
        std::fs::remove_dir(&root)?;
        Ok(())
    }

    /// The code-laid-out scene of each bundled scenario, for both pilots, at the first
    /// placement.
    fn scenes() -> Result<Vec<(String, Scene)>, String> {
        let catalogue =
            Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
                .map_err(|e| e.to_string())?;
        let mut scenes = Vec::new();
        for info in catalogue.scenarios() {
            let scenario = catalogue.scenario(&info.id).map_err(|e| e.to_string())?;
            let (mut engine, _) =
                Engine::<GlidePath>::new(scenario, 5).map_err(|e| e.to_string())?;
            for seat in Seat::ALL {
                engine
                    .submit(seat, Action::Ready, Duration::ZERO)
                    .map_err(|e| e.to_string())?;
            }
            for seat in Seat::ALL {
                let view = engine.view(seat);
                let choices = view.options(&[]);
                let input = Input {
                    view: &view,
                    choices: &choices,
                    steps: &[],
                    marked: &[],
                };
                scenes.push((
                    format!("{} {seat}", info.id),
                    scene::build(input, &CodeLayout),
                ));
            }
        }
        Ok(scenes)
    }

    #[test]
    fn the_bundled_skin_is_valid() -> Result<(), String> {
        let skin = bundled()?;
        assert_ne!(skin.art, Vec::<ArtDef>::new());
        Ok(())
    }

    #[test]
    fn obsolete_and_inapplicable_metadata_is_rejected() {
        for text in [
            TINY_TRACK_SKIN.replace("content: Approach(", "token_size: Some(40), content: Approach("),
            TINY_TRACK_SKIN.replace("traffic: (-0.5, 0, 1, 0.5)", "traffic: (-0.5, 0, 1, 0.5), retry: (0, 0)"),
            TINY_TRACK_SKIN.replace("retry: (-0.45, 0.05)", "retry: (-0.45, 0.05), traffic: (0, 0, 1, 1)"),
            TINY_TRACK_SKIN.replace("retry: (-0.45, 0.05)", "retry: (-0.45, 0.05), printed_steps: [(altitude: 1, first: Captain, retry: true), (altitude: 0, first: Captain)]"),
            "Skin(version: 10, component_sizes: [(Board(Hand), (100, 100))])".into(),
        ] {
            assert!(Skin::parse(&text).is_err(), "{text}");
        }
        let geometry = include_str!("../../tests/fixtures/board-geometry.ron");
        for text in [
            geometry.replace("board: Wind, width:", "board: Hand, width:"),
            geometry.replace(
                "board: Wind, width:",
                "board: Wind, tracks: [(Fuel, [])], width:",
            ),
            geometry.replace(
                "board: Wind, width:",
                "board: Wind, fault_slots: [(1, 1)], width:",
            ),
            geometry.replace(
                "board: Wind, width:",
                "board: Wind, supplies: [(Focus, [(1,1),(2,2),(3,3)])], width:",
            ),
            geometry.replace(
                "(WindPlane, Point((139, 138)))",
                "(WindPlane, Point((139, 138))), (Segment(0), Point((0, 0)))",
            ),
        ] {
            assert_ne!(text, geometry);
            assert!(Skin::parse(&text).is_err());
        }
        assert!(
            Skin::parse("Skin(version: 7)").is_err_and(|e| e.contains("unsupported skin version"))
        );
    }

    #[test]
    fn default_skin_uses_generated_frame_and_instruments() -> Result<(), String> {
        let skin = bundled()?;
        for board in [Board::TrackFrame, Board::Instruments] {
            assert!(skin.art(ArtKey::Plate(board)).is_none());
            assert!(skin.plate(board).is_none());
        }
        assert_eq!(SkinLayout(&skin).track_frame(), CodeLayout.track_frame());
        assert_eq!(
            SkinLayout(&skin).instruments(4, 3),
            CodeLayout.instruments(4, 3)
        );
        Ok(())
    }

    #[test]
    fn bundled_artwork_is_mapped_for_every_transcribed_scenario() -> Result<(), String> {
        let skin = bundled()?;
        let layout = SkinLayout(&skin);
        let catalogue =
            Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
                .map_err(|e| e.to_string())?;
        let mut count = 0;
        for info in catalogue.scenarios() {
            let scenario = catalogue.scenario(&info.id).map_err(|e| e.to_string())?;
            if is_fictional_scenario(&info.id) {
                assert!(layout.scenario_art(&scenario.id).is_none());
                assert!(layout.approach_art(&scenario.route.id).is_none());
            } else {
                assert!(layout.scenario_art(&scenario.id).is_some(), "{}", info.id);
                assert!(
                    layout.approach_art(&scenario.route.id).is_some(),
                    "{}",
                    info.id
                );
                count += 1;
            }
        }
        assert_eq!(count, 55);
        assert!(layout.approach_art("missing-route").is_none());
        assert!(layout.scenario_art("missing-scenario").is_none());
        assert!(SkinLayout(&Skin::default()).scenario_art("YUL").is_none());
        Ok(())
    }

    #[test]
    fn sliding_track_plates_cannot_change_window_geometry() {
        let code = CodeLayout.track_frame();
        let anchors: Vec<_> = code
            .anchors()
            .iter()
            .skip(1)
            .map(|(anchor, rect)| {
                format!(
                    "({anchor:?}, Point(({}, {})))",
                    rect.x + rect.w / 2.0 + 1.0,
                    rect.y + rect.h / 2.0
                )
            })
            .collect();
        let text = format!(
            "Skin(version: 10, plates: [(board: TrackFrame, width: {}, height: {}, anchors: [{}])])",
            code.width,
            code.height,
            anchors.join(", ")
        );
        assert!(Skin::parse(&text).is_err_and(|error| error.contains("generated")));
    }

    #[test]
    fn every_key_a_scene_uses_is_in_the_catalogue() -> Result<(), String> {
        let all = ArtKey::all();
        for (name, scene) in scenes()? {
            for board in scene.boards() {
                for element in &board.elements {
                    assert!(all.contains(&element.art), "{name}: {:?}", element.art);
                }
            }
        }
        Ok(())
    }

    /// Information only: which keys are hand-drawn (`cargo test coverage -- --nocapture`).
    #[test]
    fn coverage_report() -> Result<(), String> {
        let skin = bundled()?;
        let all = ArtKey::all();
        let (drawn, code): (Vec<ArtKey>, Vec<ArtKey>) =
            all.iter().partition(|key| skin.art(**key).is_some());
        println!("Hand-drawn: {} of {} art keys", drawn.len(), all.len());
        for key in &drawn {
            println!("  {key:?}");
        }
        println!("Code-drawn: {}", code.len());
        let plates: Vec<String> = skin
            .plates
            .iter()
            .map(|p| format!("{:?}", p.board))
            .collect();
        println!("Hand-drawn plates: {}", plates.join(", "));
        assert_eq!(drawn.len() + code.len(), all.len());
        Ok(())
    }

    #[test]
    fn mistakes_in_a_skin_are_reported() -> Result<(), String> {
        let cases = [
            ("Skin(version: 10, art: [])", "art"),
            ("Skin(version: 10, versoin: 1)", "versoin"),
            (
                "Skin(version: 10, plates: [(board: Hand, \
                 width: 10, height: 10, anchors: [(HandDie(0), Point((NaN, 5)))])])",
                "invalid geometry",
            ),
        ];
        for (text, expected) in cases {
            let error = Skin::parse(text)
                .err()
                .ok_or_else(|| format!("accepted: {text}"))?;
            assert!(error.contains(expected), "{error}");
        }
        let missing = Skin::parse("Skin()")
            .err()
            .ok_or("accepted missing version")?;
        assert!(missing.contains("version"), "{missing}");
        let unsupported = Skin::parse("Skin(version: 1, future_field: true)")
            .err()
            .ok_or("accepted unsupported version")?;
        assert!(
            unsupported.contains("unsupported skin version 1"),
            "{unsupported}"
        );
        assert!(unsupported.contains("expected 10"), "{unsupported}");
        let previous = Skin::parse("Skin(version: 6)")
            .err()
            .ok_or("accepted the previous filename contract")?;
        assert!(
            previous.contains("unsupported skin version 6"),
            "{previous}"
        );
        assert!(Skin::parse("Skin(version: 10)").is_ok());
        Ok(())
    }

    #[test]
    fn illustrated_geometry_requires_points_and_three_supply_positions() -> Result<(), String> {
        let geometry = include_str!("../../tests/fixtures/board-geometry.ron");
        for (text, expected) in [
            (geometry.replace("width: 607", "width: 0"), "dimensions"),
            (
                geometry.replace("(LowDrag, [", "(HighDrag, ["),
                "track is listed twice",
            ),
            (
                geometry.replace("(42.2, 742.2)", "(NaN, 742.2)"),
                "supply has invalid geometry",
            ),
            (
                geometry.replace(
                    "(Focus, [(42.2, 742.2), (78.2, 742.2), (114.2, 742.2)])",
                    "(Focus, [])",
                ),
                "Focus supply requires exactly 3 positions",
            ),
            (
                geometry.replace(", (114.2, 742.2)", ""),
                "Focus supply requires exactly 3 positions",
            ),
            (
                geometry.replace("(85.5, 31.5)", "(85.5, 31.5), (115.5, 31.5)"),
                "Retry supply requires exactly 3 positions",
            ),
            (
                geometry.replace(
                    "(ApproachWindow, Point((190, 50)))",
                    "(ApproachWindow, Area((112.5, 5, 155, 90)))",
                ),
                "anchor geometry does not match",
            ),
            (
                geometry.replace(
                    "(BrakeCover(0), Area((183, 688, 64, 36)))",
                    "(SlotLight((station: Brakes, index: 0)), Point((215, 706)))",
                ),
                "missing BrakeCover(0)",
            ),
            (
                geometry.replace("(Fuel, [", "(Brakes, ["),
                "Brakes track is not used on Fuel",
            ),
            (
                geometry.replace("board: Main,", "board: Main, pivots: [(Axis, (0.5, 0.5))],"),
                "Unexpected field",
            ),
        ] {
            assert_ne!(
                text, geometry,
                "test replacement did not change the fixture"
            );
            let error = Skin::parse(&text)
                .err()
                .ok_or("accepted invalid geometry")?;
            assert!(error.contains(expected), "{error}");
        }
        assert!(
            Skin::parse(&geometry.replace(
                "(DescentWindow, Point((419, 50)))",
                "(DescentWindow, Point((277.5, 50)))",
            ))
            .is_ok()
        );
        Ok(())
    }

    #[test]
    fn generated_board_geometry_cannot_be_overridden() {
        let code = CodeLayout.hand(2);
        let anchors: Vec<String> = code
            .anchors()
            .iter()
            .skip(1)
            .map(|(anchor, r)| {
                format!(
                    "({anchor:?}, Point(({}, {})))",
                    r.x + r.w / 2.0,
                    r.y + r.h / 2.0
                )
            })
            .collect();
        let text = format!(
            "Skin(version: 10, plates: [(board: Hand, \
             width: {}, height: {}, anchors: [{}])])",
            code.width,
            code.height,
            anchors.join(", ")
        );
        assert!(Skin::parse(&text).is_err_and(|error| error.contains("generated")));
    }
}
