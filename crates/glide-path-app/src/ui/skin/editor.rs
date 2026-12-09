//! Authored skin geometry, reversible edits, and conflict-checked file saving.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use glide_path_rules::Seat;
use serde::{Deserialize, Serialize};

use super::ComponentKind;
use super::Skin;
use super::geometry::{PlateDef, PointId, Supply, Track, anchor_is_area};
use crate::ui::art::{Anchor, ArtKey, Board};
use crate::ui::layout::Rect;

pub(crate) fn wrap_rotation(degrees: f32) -> f32 {
    let wrapped = degrees.rem_euclid(360.0);
    if wrapped >= 360.0 { 0.0 } else { wrapped }
}

/// A stable location in an authored plate, not a generated runtime anchor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Target {
    Anchor(usize),
    Marker(usize, usize),
    SupplyPosition(usize, usize),
    FaultSlot(usize),
    Origin(Board),
    BoardRotation,
}

/// The selected rectangle's editable properties in reference-canvas coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Properties {
    pub(crate) bounds: Rect,
    pub(crate) angle: Option<f32>,
    pub(crate) step: Option<f32>,
}

impl Target {
    fn point_id(self, plate: &PlateDef) -> Option<PointId> {
        match self {
            Self::Anchor(i)
                if !self.is_area(plate)
                    && !self.is_indicator(plate)
                    && !self.is_track_alignment(plate) =>
            {
                Some(PointId::Anchor(plate.anchors.get(i)?.0))
            }
            Self::SupplyPosition(i, n) => Some(PointId::Supply(plate.supplies.get(i)?.0, n)),
            Self::FaultSlot(i) => Some(PointId::FaultSlot(i)),
            _ => None,
        }
    }

    pub(crate) fn is_area(self, plate: &PlateDef) -> bool {
        match self {
            Self::Anchor(index) => plate
                .anchors
                .get(index)
                .is_some_and(|(anchor, _)| anchor_is_area(*anchor)),
            _ => false,
        }
    }

    pub(crate) fn is_track_alignment(self, plate: &PlateDef) -> bool {
        matches!(self, Self::Anchor(i) if plate.anchors.get(i).is_some_and(|(anchor, _)| {
            matches!(anchor, Anchor::ApproachWindow | Anchor::DescentWindow)
        }))
    }

    pub(crate) fn label(self, plate: &PlateDef) -> String {
        match self {
            Self::Anchor(i) => plate.anchors.get(i).map(|(a, _)| match a {
                Anchor::Slot(id) => format!("{id} die space"),
                Anchor::BrakeCover(index) => {
                    format!("Ordinary brake {} cover (Ice Brakes only)", index + 1)
                }
                Anchor::SlotSwitch(id, on) => {
                    format!("{id} switch ({})", if *on { "on" } else { "off" })
                }
                _ => format!("{a:?}"),
            }),
            Self::Marker(i, n) => plate.tracks.get(i).map(|(k, _)| match k {
                Track::LowDrag | Track::HighDrag => format!("{k:?} threshold {}", n + 2),
                Track::Brakes => format!("Brake rating {n}"),
                Track::Fuel => format!("Fuel level {}", 20 - i32::try_from(n).unwrap_or(20)),
                Track::Icy => format!("Icy: {n} rungs completed"),
            }),
            Self::SupplyPosition(i, n) => plate
                .supplies
                .get(i)
                .map(|(k, _)| format!("{k:?} token {}", n + 1)),
            Self::FaultSlot(i) => Some(format!("Fault die space {}", i + 1)),
            Self::BoardRotation => Some("Wind board reversal preview".to_owned()),
            Self::Origin(board) => Some(format!(
                "{board:?} origin{}",
                if board
                    .origin()
                    .is_some_and(|a| plate.anchors.iter().any(|(anchor, _)| *anchor == a))
                {
                    ""
                } else {
                    " (not set)"
                }
            )),
        }
        .unwrap_or_else(|| "Missing element".to_owned())
    }

    pub(crate) fn art(self, plate: &PlateDef) -> Option<ArtKey> {
        match self {
            Self::Anchor(i) => match plate.anchors.get(i)?.0 {
                Anchor::Slot(id) => Some(ArtKey::Die(
                    if id.station == glide_path_rules::StationKind::Flaps
                        || (matches!(
                            id.station,
                            glide_path_rules::StationKind::Attitude
                                | glide_path_rules::StationKind::Thrust
                                | glide_path_rules::StationKind::Comms
                        ) && id.index > 0)
                    {
                        Seat::FirstOfficer
                    } else {
                        Seat::Captain
                    },
                    2,
                )),
                Anchor::SlotSwitch(..) => Some(ArtKey::Switch),
                Anchor::Axis => Some(ArtKey::Axis),
                Anchor::WindPlane => Some(ArtKey::WindPlane),
                Anchor::ModuleCell(glide_path_rules::ModuleTag::Trainee, n) => {
                    Some(ArtKey::TraineeToken(u8::try_from(n + 1).ok()?))
                }
                Anchor::ModuleCell(glide_path_rules::ModuleTag::SystemFaults, _) => {
                    Some(ArtKey::Fault(None))
                }
                _ => None,
            },
            Self::Marker(i, _) => Some(match plate.tracks.get(i)?.0 {
                Track::LowDrag => ArtKey::DragMarker(Seat::Captain),
                Track::HighDrag => ArtKey::DragMarker(Seat::FirstOfficer),
                Track::Brakes | Track::Icy => ArtKey::BrakeMarker,
                Track::Fuel => ArtKey::FuelMarker,
            }),
            Self::SupplyPosition(i, _) => Some(match plate.supplies.get(i)?.0 {
                Supply::Focus => ArtKey::Focus,
                Supply::Retry => ArtKey::Retry,
            }),
            Self::FaultSlot(_) => Some(ArtKey::Die(Seat::Captain, 2)),
            Self::Origin(board) => Some(ArtKey::Plate(board)),
            Self::BoardRotation => Some(ArtKey::Plate(plate.board)),
        }
    }

    pub(crate) fn properties(self, plate: &PlateDef) -> Option<Properties> {
        let bounds = match self {
            Self::Anchor(i) => plate.anchors.get(i)?.1,
            Self::Marker(i, n) => *plate.tracks.get(i)?.1.get(n)?,
            Self::SupplyPosition(i, n) => *plate.supplies.get(i)?.1.get(n)?,
            Self::FaultSlot(i) => *plate.fault_slots.get(i)?,
            Self::BoardRotation => (0.0, 0.0, plate.width, plate.height),
            Self::Origin(board) => {
                if plate.board != Board::Main {
                    return None;
                }
                let anchor = board.origin()?;
                plate
                    .anchors
                    .iter()
                    .find(|(a, _)| *a == anchor)
                    .map_or_else(
                        || match board {
                            Board::Fuel => (-plate.width / 4.0, 0.0, 1.0, 1.0),
                            Board::Trainee => (0.0, plate.height + 10.0, 1.0, 1.0),
                            Board::Faults => (plate.width + 10.0, plate.height / 2.0, 1.0, 1.0),
                            _ => (plate.width + 10.0, 0.0, 1.0, 1.0),
                        },
                        |(_, bounds)| *bounds,
                    )
            }
        };
        let angle = if let Self::Marker(i, n) = self {
            let kind = plate.tracks.get(i)?.0;
            Some(
                plate
                    .track_rotations
                    .iter()
                    .find(|(k, _)| *k == kind)
                    .and_then(|(_, angles)| angles.get(n))
                    .copied()
                    .unwrap_or(0.0),
            )
        } else {
            self.point_id(plate).map(|id| {
                plate
                    .rotations
                    .iter()
                    .find(|(key, _)| *key == id)
                    .map_or(0.0, |(_, angle)| *angle)
            })
        };
        Some(Properties {
            bounds: Rect::new(bounds.0, bounds.1, bounds.2, bounds.3),
            angle: angle.map(wrap_rotation),
            step: matches!(self.art(plate), Some(ArtKey::Axis)).then_some(
                plate
                    .axis_step
                    .unwrap_or(crate::ui::layout::DEFAULT_AXIS_STEP),
            ),
        })
    }

    fn set(self, plate: &mut PlateDef, properties: Properties) -> Result<(), String> {
        if let Some(id) = self.point_id(plate)
            && let Some(angle) = properties.angle
        {
            if !angle.is_finite() {
                return Err("rotation must be finite".into());
            }
            let angle = wrap_rotation(angle);
            plate.rotations.retain(|(existing, _)| *existing != id);
            if angle != 0.0 {
                plate.rotations.push((id, angle));
            }
        }
        if matches!(self.art(plate), Some(ArtKey::Axis)) {
            plate.axis_step = properties.step;
        }
        let p = properties.bounds;
        let bounds = (p.x, p.y, p.w, p.h);
        let missing = || "The selected geometry no longer exists".to_owned();
        match self {
            Self::Anchor(i) => plate.anchors.get_mut(i).ok_or_else(missing)?.1 = bounds,
            Self::Marker(i, n) => {
                let (kind, boxes) = plate.tracks.get_mut(i).ok_or_else(missing)?;
                *boxes.get_mut(n).ok_or_else(missing)? = bounds;
                if let Some(angle) = properties.angle {
                    if angle != 0.0 && !plate.track_rotations.iter().any(|(k, _)| k == kind) {
                        plate.track_rotations.push((*kind, vec![0.0; boxes.len()]));
                    }
                    if let Some((_, angles)) =
                        plate.track_rotations.iter_mut().find(|(k, _)| k == kind)
                    {
                        *angles.get_mut(n).ok_or_else(missing)? = wrap_rotation(angle);
                    }
                    plate
                        .track_rotations
                        .retain(|(_, angles)| angles.iter().any(|angle| *angle != 0.0));
                }
            }
            Self::SupplyPosition(i, n) => {
                *plate
                    .supplies
                    .get_mut(i)
                    .ok_or_else(missing)?
                    .1
                    .get_mut(n)
                    .ok_or_else(missing)? = bounds;
            }
            Self::FaultSlot(i) => *plate.fault_slots.get_mut(i).ok_or_else(missing)? = bounds,
            Self::BoardRotation => {}
            Self::Origin(board) => {
                if plate.board != Board::Main {
                    return Err("Module origins belong on Main".into());
                }
                let anchor = board.origin().ok_or("Unsupported module origin")?;
                let bounds = (p.x, p.y, 1.0, 1.0);
                if let Some((_, existing)) = plate.anchors.iter_mut().find(|(a, _)| *a == anchor) {
                    *existing = bounds;
                } else {
                    plate.anchors.push((anchor, bounds));
                }
            }
        }
        Ok(())
    }

    pub(crate) fn is_indicator(self, plate: &PlateDef) -> bool {
        match self {
            Self::BoardRotation => plate.board == Board::Wind,
            Self::Anchor(i) => plate
                .anchors
                .get(i)
                .is_some_and(|(anchor, _)| matches!(anchor, Anchor::Axis | Anchor::WindPlane)),
            _ => false,
        }
    }

    pub(crate) fn preview_step(self, plate: &PlateDef) -> f32 {
        if self == Self::BoardRotation {
            return 180.0;
        }
        match self.art(plate) {
            Some(ArtKey::WindPlane) => crate::ui::layout::wind_step(),
            Some(ArtKey::Axis) => plate
                .axis_step
                .unwrap_or(crate::ui::layout::DEFAULT_AXIS_STEP),
            _ => 1.0,
        }
    }
}

pub(crate) fn targets(plate: &PlateDef) -> Vec<Target> {
    let mut result: Vec<_> = plate
        .anchors
        .iter()
        .enumerate()
        .filter(|(_, (a, _))| {
            !Board::MODULES
                .iter()
                .any(|board| board.origin() == Some(*a))
        })
        .map(|(i, _)| Target::Anchor(i))
        .collect();
    for (i, (_, boxes)) in plate.tracks.iter().enumerate() {
        result.extend((0..boxes.len()).map(|n| Target::Marker(i, n)));
    }
    for (i, (_, positions)) in plate.supplies.iter().enumerate() {
        result.extend((0..positions.len()).map(|n| Target::SupplyPosition(i, n)));
    }
    result.extend((0..plate.fault_slots.len()).map(Target::FaultSlot));
    if plate.board == Board::Main {
        result.extend(Board::MODULES.into_iter().map(Target::Origin));
    }
    if plate.board == Board::Wind {
        result.push(Target::BoardRotation);
    }
    result
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WorkspaceItem {
    pub(crate) file: String,
    pub(crate) center: (f32, f32),
    pub(crate) angle: f32,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Workspace {
    items: Vec<WorkspaceItem>,
}

impl Workspace {
    fn check(&self) -> Result<(), String> {
        for item in &self.items {
            if item.file.is_empty()
                || !item.center.0.is_finite()
                || !item.center.1.is_finite()
                || !item.angle.is_finite()
            {
                return Err("workspace item has invalid file or geometry".into());
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Snapshot {
    skin: Skin,
    workspace: Vec<WorkspaceItem>,
}

/// Skin artwork settings and editor-only workspace have separate source files.
#[derive(Debug)]
pub(crate) struct Document {
    pub(crate) path: PathBuf,
    pub(crate) skin: Skin,
    pub(crate) workspace: Vec<WorkspaceItem>,
    saved: Snapshot,
    source: String,
    workspace_source: Option<String>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    gesture: Option<Snapshot>,
}

impl Document {
    pub(crate) fn open_or_create(path: &Path) -> Result<Self, String> {
        match fs::symlink_metadata(path) {
            Ok(_) => Self::open(path),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Self::create(path),
            Err(error) => Err(format!("cannot inspect {}: {error}", path.display())),
        }
    }

    pub(crate) fn create(path: &Path) -> Result<Self, String> {
        use bevy::asset::RenderAssetUsages;
        use bevy::image::{CompressedImageFormats, Image, ImageSampler, ImageType};

        if path
            .try_exists()
            .map_err(|error| format!("cannot inspect {}: {error}", path.display()))?
        {
            return Err(format!(
                "cannot create {}: file already exists",
                path.display()
            ));
        }
        let folder = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let template = include_str!("../../../tests/fixtures/board-geometry.ron");
        let mut skin = Skin::parse_raw(template)?;
        skin.component_sizes.clear();
        let mut files: Vec<_> = ArtKey::all()
            .into_iter()
            .filter_map(|key| crate::ui::asset_paths::fixed(key).map(|(file, _)| (key, file)))
            .collect();
        let mut diagnostics = Vec::new();
        skin.discover_ids(folder, &mut diagnostics);
        if !diagnostics.is_empty() {
            return Err(diagnostics.join("; "));
        }
        files.extend(skin.art.iter().map(|art| (art.key, art.file.clone())));
        for (key, file) in files {
            let Some(kind) = ComponentKind::of(key) else {
                continue;
            };
            if skin
                .component_sizes
                .iter()
                .any(|(candidate, _)| *candidate == kind)
            {
                continue;
            }
            let bytes = match fs::read(folder.join(&file)) {
                Ok(bytes) => bytes,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => {
                    return Err(format!(
                        "cannot read {}: {error}",
                        folder.join(&file).display()
                    ));
                }
            };
            let image = Image::from_buffer(
                &bytes,
                ImageType::Extension("png"),
                CompressedImageFormats::NONE,
                true,
                ImageSampler::Default,
                RenderAssetUsages::default(),
            )
            .map_err(|error| format!("cannot decode {}: {error}", folder.join(&file).display()))?;
            let width =
                f32::from(u16::try_from(image.width()).map_err(|_| "image width is too large")?);
            let height =
                f32::from(u16::try_from(image.height()).map_err(|_| "image height is too large")?);
            if let Some(track) = kind.track() {
                if !skin
                    .track_widths
                    .iter()
                    .any(|(candidate, _)| *candidate == track)
                {
                    skin.track_widths.push((track, width));
                }
            } else {
                skin.component_sizes.push((kind, (width, height)));
            }
        }
        skin.art.clear();
        skin.ids.clear();
        if !skin
            .component_sizes
            .iter()
            .any(|(kind, _)| *kind == ComponentKind::Board(Board::Main))
        {
            return Err(format!(
                "missing main board image beside {}",
                path.display()
            ));
        }
        let text =
            ron::ser::to_string_pretty(&skin, ron::ser::PrettyConfig::default().struct_names(true))
                .map_err(|e| format!("cannot serialize skin: {e}"))?;
        write_new(path, format!("{text}\n").as_bytes())?;
        Self::open(path)
    }

    pub(crate) fn open(path: &Path) -> Result<Self, String> {
        let path = path
            .canonicalize()
            .map_err(|e| format!("cannot open {}: {e}", path.display()))?;
        let source = fs::read_to_string(&path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let skin = Skin::parse_raw(&source)?;
        skin.check()?;
        if skin.plates.is_empty() {
            return Err(
                "The editor requires at least one physical board definition in plates".to_owned(),
            );
        }
        let workspace_path = path.with_file_name(".workspace.ron");
        let workspace_source = read_optional(&workspace_path)?;
        let workspace = match &workspace_source {
            Some(text) => {
                let workspace: Workspace = ron::from_str(text)
                    .map_err(|error| format!("{}: {error}", workspace_path.display()))?;
                workspace
                    .check()
                    .map_err(|error| format!("{}: {error}", workspace_path.display()))?;
                workspace.items
            }
            None => Vec::new(),
        };
        let mut document = Self {
            path,
            saved: Snapshot {
                skin: skin.clone(),
                workspace: workspace.clone(),
            },
            skin,
            workspace,
            source,
            workspace_source,
            undo: Vec::new(),
            redo: Vec::new(),
            gesture: None,
        };
        if let Some(folder) = document.path.parent()
            && folder.file_name().is_none_or(|name| name != "default")
            && let Some(root) = folder.parent()
            && let Ok(Some((fallback, _))) = Skin::read(root, "default")
        {
            document.set_context(&fallback);
        }
        Ok(document)
    }

    pub(crate) fn dirty(&self) -> bool {
        self.skin != self.saved.skin || self.workspace != self.saved.workspace
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            skin: self.skin.clone(),
            workspace: self.workspace.clone(),
        }
    }

    fn restore(&mut self, snapshot: Snapshot) {
        self.skin = snapshot.skin;
        self.workspace = snapshot.workspace;
    }

    pub(crate) fn set_context(&mut self, source: &Skin) {
        self.skin.inherited_ability_title = source.ability_title;
        self.saved.skin.inherited_ability_title = source.ability_title;
        self.skin
            .inherited_ability_cards
            .clone_from(&source.ability_cards);
        self.saved
            .skin
            .inherited_ability_cards
            .clone_from(&source.ability_cards);
        let sizes = &source.component_sizes;
        self.skin.inherited_sizes.clone_from(sizes);
        self.saved.skin.inherited_sizes.clone_from(sizes);
        self.skin
            .inherited_track_widths
            .clone_from(&source.track_widths);
        self.saved
            .skin
            .inherited_track_widths
            .clone_from(&source.track_widths);
        for snapshot in self
            .undo
            .iter_mut()
            .chain(&mut self.redo)
            .chain(self.gesture.iter_mut())
        {
            snapshot.skin.inherited_ability_title = source.ability_title;
            snapshot
                .skin
                .inherited_ability_cards
                .clone_from(&source.ability_cards);
            snapshot.skin.inherited_sizes.clone_from(sizes);
            snapshot
                .skin
                .inherited_track_widths
                .clone_from(&source.track_widths);
        }
    }

    pub(crate) fn properties(&self, board: usize, target: Target) -> Option<Properties> {
        let plate = self.skin.plates.get(board)?;
        let mut properties = target.properties(plate)?;
        if let Target::Origin(module) = target {
            let (w, h) = self.skin.board_size(module);
            let (main_w, main_h) = self.skin.board_size(plate.board);
            properties.bounds.w = w * plate.width / main_w;
            properties.bounds.h = h * plate.height / main_h;
        } else if let Some(art) = target.art(plate) {
            properties.bounds = self
                .skin
                .local_component_rect(plate.board, art, properties.bounds);
        }
        Some(properties)
    }

    pub(crate) fn change(
        &mut self,
        board: usize,
        target: Target,
        properties: Properties,
    ) -> Result<(), String> {
        let candidate = self.changed(board, target, properties)?;
        self.replace(candidate);
        Ok(())
    }

    pub(crate) fn check_change(
        &self,
        board: usize,
        target: Target,
        properties: Properties,
    ) -> Result<(), String> {
        self.changed(board, target, properties).map(|_| ())
    }

    fn changed(
        &self,
        board: usize,
        target: Target,
        properties: Properties,
    ) -> Result<Skin, String> {
        let mut candidate = self.skin.clone();
        let plate = candidate.plates.get_mut(board).ok_or("Missing board")?;
        let mut stored = properties;
        if !target.is_area(plate) && !matches!(target, Target::Origin(_)) {
            let old = target.properties(plate).ok_or("Missing target")?.bounds;
            stored.bounds = Rect::new(
                properties.bounds.x + properties.bounds.w / 2.0 - old.w / 2.0,
                properties.bounds.y + properties.bounds.h / 2.0 - old.h / 2.0,
                old.w,
                old.h,
            );
        }
        target.set(plate, stored)?;
        candidate.check()?;
        Ok(candidate)
    }

    pub(crate) fn component_size(
        &mut self,
        kind: ComponentKind,
        width: f32,
        height: f32,
    ) -> Result<(), String> {
        if let Some(track) = kind.track() {
            return self.edit(|candidate| {
                candidate.track_widths.retain(|(kind, _)| *kind != track);
                candidate.track_widths.push((track, width));
            });
        }
        self.edit(|candidate| {
            if let Some((_, current)) = candidate
                .component_sizes
                .iter_mut()
                .find(|(token, _)| *token == kind)
            {
                *current = (width, height);
            } else {
                candidate.component_sizes.push((kind, (width, height)));
            }
        })
    }

    pub(crate) fn edit(&mut self, change: impl FnOnce(&mut Skin)) -> Result<(), String> {
        self.edit_workspace(|skin, _| change(skin))
    }

    pub(crate) fn edit_workspace(
        &mut self,
        change: impl FnOnce(&mut Skin, &mut Vec<WorkspaceItem>),
    ) -> Result<(), String> {
        let mut candidate = self.snapshot();
        change(&mut candidate.skin, &mut candidate.workspace);
        candidate.skin.check()?;
        Workspace {
            items: candidate.workspace.clone(),
        }
        .check()?;
        self.replace_snapshot(candidate);
        Ok(())
    }

    fn replace(&mut self, candidate: Skin) {
        self.replace_snapshot(Snapshot {
            skin: candidate,
            workspace: self.workspace.clone(),
        });
    }

    fn replace_snapshot(&mut self, candidate: Snapshot) {
        if candidate != self.snapshot() {
            if self.gesture.is_none() {
                self.undo.push(self.snapshot());
                self.redo.clear();
            }
            self.restore(candidate);
        }
    }

    pub(crate) fn begin_gesture(&mut self) {
        self.gesture = Some(self.snapshot());
    }

    pub(crate) fn finish_gesture(&mut self) {
        if let Some(before) = self.gesture.take()
            && before != self.snapshot()
        {
            self.undo.push(before);
            self.redo.clear();
        }
    }

    pub(crate) fn undo(&mut self) {
        self.finish_gesture();
        if let Some(previous) = self.undo.pop() {
            self.redo.push(self.snapshot());
            self.restore(previous);
        }
    }

    pub(crate) fn redo(&mut self) {
        self.finish_gesture();
        if let Some(next) = self.redo.pop() {
            self.undo.push(self.snapshot());
            self.restore(next);
        }
    }

    pub(crate) fn text(&self) -> Result<String, String> {
        self.skin.check()?;
        let pretty = ron::ser::PrettyConfig::default().struct_names(true);
        let text = ron::ser::to_string_pretty(&self.skin, pretty)
            .map_err(|e| format!("cannot serialize skin: {e}"))?;
        // Verify that export is consumable by the normal loader before touching the source.
        let roundtrip = Skin::parse_raw(&text)?;
        roundtrip.check()?;
        let mut authored = self.skin.clone();
        authored.inherited_sizes.clear();
        authored.inherited_ability_cards.clear();
        authored.inherited_ability_title = None;
        authored.inherited_track_widths.clear();
        if roundtrip != authored {
            return Err("Skin export did not round-trip the authored document".to_owned());
        }
        Ok(format!("{text}\n"))
    }

    pub(crate) fn save(&mut self) -> Result<Vec<PathBuf>, String> {
        self.finish_gesture();
        let text = self.text()?;
        let workspace = Workspace {
            items: self.workspace.clone(),
        };
        workspace.check()?;
        let workspace_text = ron::ser::to_string_pretty(
            &workspace,
            ron::ser::PrettyConfig::default().struct_names(true),
        )
        .map_err(|error| format!("cannot serialize workspace: {error}"))?;
        let workspace_text = format!("{workspace_text}\n");
        let workspace_path = self.path.with_file_name(".workspace.ron");
        let current = fs::read_to_string(&self.path)
            .map_err(|e| format!("cannot reread {}: {e}", self.path.display()))?;
        if current != self.source {
            return Err("skin.ron changed outside the editor; reopen it before saving".to_owned());
        }
        if read_optional(&workspace_path)? != self.workspace_source {
            return Err(
                ".workspace.ron changed outside the editor; reopen it before saving".into(),
            );
        }
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| format!("cannot timestamp backup: {e}"))?
            .as_nanos();
        let mut backups = Vec::new();
        if self.workspace != self.saved.workspace || self.workspace_source.is_none() {
            if let Some(backup) = save_file(
                &workspace_path,
                &workspace_text,
                self.workspace_source.as_deref(),
                nonce,
            )? {
                backups.push(backup);
            }
            self.workspace_source = Some(workspace_text);
            self.saved.workspace.clone_from(&self.workspace);
        }
        if self.skin != self.saved.skin {
            if let Some(backup) = save_file(&self.path, &text, Some(&self.source), nonce)? {
                backups.push(backup);
            }
            self.source = text;
            self.saved.skin.clone_from(&self.skin);
        }
        Ok(backups)
    }
}

fn read_optional(path: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("cannot read {}: {error}", path.display())),
    }
}

fn save_file(
    path: &Path,
    text: &str,
    source: Option<&str>,
    nonce: u128,
) -> Result<Option<PathBuf>, String> {
    let backup = if let Some(source) = source {
        let backup = path.with_extension(format!("ron.{nonce}.bak"));
        write_new(&backup, source.as_bytes())?;
        Some(backup)
    } else {
        None
    };
    replace_file(path, text, nonce).map_err(|error| {
        if let Some(backup) = &backup {
            format!("{error}; original backup: {}", backup.display())
        } else {
            error
        }
    })?;
    Ok(backup)
}

fn replace_file(path: &Path, text: &str, nonce: u128) -> Result<(), String> {
    let temporary = path.with_extension(format!("ron.{nonce}.tmp"));
    if let Err(error) = write_new(&temporary, text.as_bytes()).and_then(|()| {
        fs::rename(&temporary, path)
            .map_err(|error| format!("cannot replace {}: {error}", path.display()))
    }) {
        return match fs::remove_file(&temporary) {
            Ok(()) => Err(error),
            Err(cleanup) if cleanup.kind() == std::io::ErrorKind::NotFound => Err(error),
            Err(cleanup) => Err(format!(
                "{error}; cannot remove {}: {cleanup}",
                temporary.display()
            )),
        };
    }
    Ok(())
}

fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| format!("cannot create {}: {e}", path.display()))?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|e| format!("cannot write {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn wind_board_reversal_is_preview_only() -> Result<(), String> {
        let (_, doc) = fixture()?;
        let board = doc
            .skin
            .plates
            .iter()
            .position(|p| p.board == Board::Wind)
            .ok_or("Wind")?;
        let before = doc.text()?;
        let p = doc
            .properties(board, Target::BoardRotation)
            .ok_or("board preview")?;
        assert_eq!(p.angle, None);
        let plate = doc.skin.plates.get(board).ok_or("Wind")?;
        assert!(Target::BoardRotation.is_indicator(plate));
        assert_eq!(Target::BoardRotation.preview_step(plate), 180.0);
        assert_eq!(doc.text()?, before);
        fs::remove_dir_all(doc.path.parent().ok_or("temporary fixture directory")?)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    use super::*;

    #[test]
    fn opening_or_creating_only_initializes_missing_files_from_pngs() -> Result<(), String> {
        const MAIN_PNG: &[u8] = &[
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 4, 0, 0, 0, 3,
            8, 6, 0, 0, 0, 180, 244, 174, 198, 0, 0, 0, 18, 73, 68, 65, 84, 120, 156, 99, 248, 207,
            192, 240, 31, 25, 51, 16, 20, 0, 0, 97, 237, 23, 233, 145, 108, 19, 4, 0, 0, 0, 0, 73,
            69, 78, 68, 174, 66, 96, 130,
        ];
        const DIE_PNG: &[u8] = &[
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 2,
            8, 6, 0, 0, 0, 114, 182, 13, 36, 0, 0, 0, 17, 73, 68, 65, 84, 120, 156, 99, 248, 207,
            192, 240, 31, 132, 25, 96, 12, 0, 71, 202, 7, 249, 103, 89, 110, 183, 0, 0, 0, 0, 73,
            69, 78, 68, 174, 66, 96, 130,
        ];
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos();
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!(".glide-fresh-{}-{nonce}", std::process::id()));
        fs::create_dir_all(folder.join("boards")).map_err(|e| e.to_string())?;
        fs::create_dir_all(folder.join("pieces").join("dice")).map_err(|e| e.to_string())?;
        fs::write(folder.join("boards").join("main.png"), MAIN_PNG).map_err(|e| e.to_string())?;
        fs::write(
            folder.join("pieces").join("dice").join("cpt_1.png"),
            DIE_PNG,
        )
        .map_err(|e| e.to_string())?;
        let path = folder.join("skin2.ron");
        let mut doc = Document::open_or_create(&path)?;
        assert_eq!(doc.skin.board_size(Board::Main), (4.0, 3.0));
        assert_eq!(
            targets(doc.skin.plates.first().ok_or("main")?)
                .iter()
                .filter(|target| matches!(target, Target::SupplyPosition(..)))
                .count(),
            6
        );
        assert_eq!(doc.skin.component_size(ComponentKind::Die), (2.0, 2.0));
        let text = doc.text()?;
        assert!(text.contains("Point("));
        assert!(text.contains("Area("));
        assert_eq!(Document::open_or_create(&path)?.skin, doc.skin);
        fs::write(folder.join("skin.ron"), "not the selected document")
            .map_err(|e| e.to_string())?;
        let (loaded, _) = Skin::read_file(&path)?.ok_or("selected skin")?;
        assert_eq!(loaded.board_size(Board::Main), (4.0, 3.0));
        assert!(Document::create(&path).is_err());
        assert_eq!(fs::read_to_string(&path).map_err(|e| e.to_string())?, text);
        doc.component_size(ComponentKind::Die, 23.0, 29.0)?;
        doc.save()?;
        fs::remove_file(folder.join("boards").join("main.png")).map_err(|e| e.to_string())?;
        let saved = fs::read_to_string(&path).map_err(|e| e.to_string())?;
        assert_eq!(Document::open_or_create(&path)?.skin, doc.skin);
        assert_eq!(fs::read_to_string(&path).map_err(|e| e.to_string())?, saved);
        fs::remove_dir_all(folder).map_err(|e| e.to_string())?;
        Ok(())
    }

    #[test]
    fn opening_or_creating_rejects_invalid_existing_files_without_replacing_them()
    -> Result<(), String> {
        let (folder, doc) = fixture()?;
        for (source, expected) in [
            ("not valid RON", "skin.ron:"),
            ("Skin(version: 6)", "unsupported skin version"),
            ("Skin(version: 8)", "unsupported skin version"),
            ("Skin(version: 11)", "unsupported skin version"),
            ("Skin(version: 10, unknown: true)", "Unexpected field"),
        ] {
            fs::write(&doc.path, source).map_err(|e| e.to_string())?;
            let error = Document::open_or_create(&doc.path)
                .err()
                .ok_or("accepted invalid skin")?;
            assert!(error.contains(expected), "{error}");
            assert_eq!(
                fs::read_to_string(&doc.path).map_err(|e| e.to_string())?,
                source
            );
            assert_eq!(fs::read_dir(&folder).map_err(|e| e.to_string())?.count(), 1);
        }
        fs::remove_dir_all(folder).map_err(|e| e.to_string())?;
        Ok(())
    }

    #[test]
    fn supplies_expose_six_editable_shared_size_positions_and_preserve_saved_edits()
    -> Result<(), String> {
        let (folder, mut doc) = fixture()?;
        let source = fs::read_to_string(&doc.path).map_err(|e| e.to_string())?;
        assert!(!doc.dirty());
        let main = doc.skin.plates.first().ok_or("main")?;
        assert_eq!(
            targets(main)
                .iter()
                .filter(|target| matches!(target, Target::SupplyPosition(..)))
                .count(),
            6
        );
        doc.component_size(ComponentKind::Focus, 47.0, 48.0)?;
        doc.component_size(ComponentKind::Retry, 37.0, 38.0)?;
        for (supply, kind, centers) in [
            (
                0,
                ComponentKind::Focus,
                [(42.2, 742.2), (78.2, 742.2), (114.2, 742.2)],
            ),
            (
                1,
                ComponentKind::Retry,
                [(25.5, 31.5), (55.5, 31.5), (85.5, 31.5)],
            ),
        ] {
            for (index, (x, y)) in centers.into_iter().enumerate() {
                let target = Target::SupplyPosition(supply, index);
                let p = doc.properties(0, target).ok_or("token")?;
                assert_eq!((p.bounds.w, p.bounds.h), doc.skin.component_size(kind));
                assert!((p.bounds.x + p.bounds.w / 2.0 - x).abs() < 0.001);
                assert!((p.bounds.y + p.bounds.h / 2.0 - y).abs() < 0.001);
            }
        }
        let target = Target::SupplyPosition(0, 2);
        let before = doc.properties(0, target).ok_or("focus token")?;
        let mut p = before;
        p.bounds.x += 100.25;
        p.angle = Some(45.0);
        doc.change(0, target, p)?;
        let edited = doc.skin.clone();
        doc.undo();
        assert_eq!(doc.properties(0, target), Some(before));
        doc.redo();
        assert_eq!(doc.skin, edited);
        assert_eq!(
            fs::read_to_string(&doc.path).map_err(|e| e.to_string())?,
            source
        );
        let backup = doc.save()?;
        assert_eq!(
            fs::read_to_string(backup.first().ok_or("missing backup")?)
                .map_err(|e| e.to_string())?,
            source
        );
        assert_eq!(Document::open(&doc.path)?.skin, edited);
        fs::remove_dir_all(folder).map_err(|e| e.to_string())?;
        Ok(())
    }

    #[test]
    fn point_rotation_and_component_sizes_round_trip() -> Result<(), String> {
        let (folder, mut doc) = fixture()?;
        let main = doc.skin.plates.first().ok_or("Main")?;
        let slot_anchor = Anchor::Slot(glide_path_rules::SlotId::new(
            glide_path_rules::StationKind::Attitude,
            0,
        ));
        let slot = Target::Anchor(
            main.anchors
                .iter()
                .position(|(a, _)| *a == slot_anchor)
                .ok_or("slot")?,
        );
        let axis = Target::Anchor(
            main.anchors
                .iter()
                .position(|(a, _)| *a == Anchor::Axis)
                .ok_or("axis")?,
        );
        assert_eq!(doc.properties(0, axis).ok_or("axis")?.angle, None);
        let mut properties = doc.properties(0, slot).ok_or("slot")?;
        assert_eq!(properties.angle, Some(0.0));
        properties.angle = Some(-45.0);
        properties.bounds.x += 20.0;
        doc.change(0, slot, properties)?;
        assert_eq!(doc.properties(0, slot).ok_or("slot")?.angle, Some(315.0));
        assert_eq!(
            doc.skin
                .plates
                .first()
                .ok_or("Main")?
                .layout()
                .turn(slot_anchor),
            315.0
        );
        let mut invalid = properties;
        invalid.angle = Some(f32::NAN);
        assert!(doc.check_change(0, slot, invalid).is_err());
        doc.component_size(ComponentKind::Axis, 200.0, 100.0)?;
        let p = doc.properties(0, axis).ok_or("axis")?;
        assert_eq!((p.bounds.w, p.bounds.h), (200.0, 100.0));
        doc.component_size(ComponentKind::Axis, 400.0, 200.0)?;
        assert_eq!(
            doc.properties(0, axis).ok_or("axis")?.bounds,
            Rect::new(p.bounds.x - 100.0, p.bounds.y - 50.0, 400.0, 200.0)
        );
        let exported = doc.text()?;
        let reloaded = Skin::parse_raw(&exported)?;
        assert_eq!(reloaded, doc.skin);
        assert_eq!(
            reloaded
                .plates
                .first()
                .ok_or("Main")?
                .layout()
                .turn(slot_anchor),
            315.0
        );
        doc.undo();
        doc.redo();
        assert_eq!(
            doc.properties(0, axis).ok_or("axis")?.bounds,
            Rect::new(p.bounds.x - 100.0, p.bounds.y - 50.0, 400.0, 200.0)
        );
        fs::remove_dir_all(folder).map_err(|e| e.to_string())?;
        Ok(())
    }

    #[test]
    fn inherited_sizes_are_resolved_without_being_saved() -> Result<(), String> {
        let (folder, mut doc) = fixture()?;
        let mut source = Skin::default();
        source
            .component_sizes
            .push((ComponentKind::Die, (81.0, 62.0)));
        doc.set_context(&source);
        assert!(!doc.dirty());
        let main = doc.skin.plates.first().ok_or("Main")?;
        let target = Target::Anchor(
            main.anchors
                .iter()
                .position(|(a, _)| matches!(a, Anchor::Slot(_)))
                .ok_or("slot")?,
        );
        let bounds = doc.properties(0, target).ok_or("properties")?.bounds;
        assert_eq!((bounds.w, bounds.h), (81.0, 62.0));
        let exported = doc.text()?;
        assert!(!exported.contains("Die"));
        doc.component_size(ComponentKind::Die, 40.0, 50.0)?;
        assert_eq!(
            doc.properties(0, target).ok_or("properties")?.bounds.w,
            40.0
        );
        doc.undo();
        assert_eq!(
            doc.properties(0, target).ok_or("properties")?.bounds.w,
            81.0
        );
        fs::remove_dir_all(folder).map_err(|e| e.to_string())?;
        Ok(())
    }

    #[test]
    fn opening_custom_skin_inherits_default_sizes_without_decoding_images() -> Result<(), String> {
        let (folder, _) = fixture()?;
        let default = folder.join("default");
        let custom = folder.join("custom");
        fs::create_dir(&default).map_err(|e| e.to_string())?;
        fs::create_dir(&custom).map_err(|e| e.to_string())?;
        let fixture = include_str!("../../../tests/fixtures/board-geometry.ron");
        let mut fallback = Skin::parse_raw(fixture)?;
        fallback
            .component_sizes
            .push((ComponentKind::Die, (77.0, 66.0)));
        let inherited = crate::ui::layout::CardLayout {
            font: 20.0,
            ..Default::default()
        };
        fallback
            .ability_cards
            .push((glide_path_rules::AbilityId::Control, inherited));
        let inherited_title = crate::ui::layout::CardTitleLayout {
            font: 30.0,
            ..Default::default()
        };
        fallback.ability_title = Some(inherited_title);
        fs::write(
            default.join("skin.ron"),
            ron::to_string(&fallback).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        fs::write(custom.join("skin.ron"), fixture).map_err(|e| e.to_string())?;
        let mut doc = Document::open(&custom.join("skin.ron"))?;
        assert_eq!(doc.skin.component_size(ComponentKind::Die), (77.0, 66.0));
        assert_eq!(
            doc.skin.ability_card(glide_path_rules::AbilityId::Control),
            inherited
        );
        assert_eq!(doc.skin.ability_title(), inherited_title);
        assert!(!doc.dirty());
        assert!(!doc.text()?.contains("Die"));
        let authored = crate::ui::layout::CardLayout {
            font: 21.0,
            ..inherited
        };
        doc.edit(|skin| {
            skin.ability_cards
                .push((glide_path_rules::AbilityId::WorkingTogether, authored));
        })?;
        doc.save()?;
        let reopened = Document::open(&custom.join("skin.ron"))?;
        assert_eq!(
            reopened
                .skin
                .ability_card(glide_path_rules::AbilityId::Control),
            inherited
        );
        assert_eq!(
            reopened
                .skin
                .ability_card(glide_path_rules::AbilityId::WorkingTogether),
            authored
        );
        assert_eq!(reopened.skin.ability_title(), inherited_title);
        assert!(Skin::parse_raw(&reopened.text()?)?.ability_title.is_none());
        assert_eq!(Skin::parse_raw(&reopened.text()?)?.ability_cards.len(), 1);
        fs::remove_dir_all(folder).map_err(|e| e.to_string())?;
        Ok(())
    }

    #[test]
    fn component_sizes_roundtrip_save_and_undo_without_moving_spaces() -> Result<(), String> {
        let (folder, mut doc) = fixture()?;
        let plates = doc.skin.plates.clone();
        assert_eq!(
            doc.skin.component_size(ComponentKind::Trainee),
            (40.0, 40.0)
        );
        doc.component_size(ComponentKind::Trainee, 85.0, 85.0)?;
        doc.undo();
        assert_eq!(
            doc.skin.component_size(ComponentKind::Trainee),
            (40.0, 40.0)
        );
        doc.redo();
        assert_eq!(
            doc.skin.component_size(ComponentKind::Trainee),
            (85.0, 85.0)
        );
        for invalid in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert!(
                doc.component_size(ComponentKind::Trainee, invalid, 85.0)
                    .is_err()
            );
            assert_eq!(
                doc.skin.component_size(ComponentKind::Trainee),
                (85.0, 85.0)
            );
        }
        doc.component_size(ComponentKind::FuelLeak, 40.0, 50.0)?;
        doc.save()?;
        let loaded = Document::open(&doc.path)?;
        assert_eq!(loaded.skin, doc.skin);
        assert_eq!(loaded.skin.plates, plates);
        doc.component_size(ComponentKind::Trainee, 85.0, 85.0)?;
        assert!(!doc.dirty());
        doc.component_size(ComponentKind::Trainee, 10.0, 20.0)?;
        assert_eq!(
            doc.skin.component_size(ComponentKind::Trainee),
            (10.0, 20.0)
        );
        assert_eq!(
            doc.skin.component_size(ComponentKind::FuelLeak),
            (40.0, 50.0)
        );
        fs::remove_dir_all(folder).map_err(|e| e.to_string())?;
        Ok(())
    }

    fn fixture() -> Result<(PathBuf, Document), String> {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos();
        let folder = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!(".glide-skin-editor-{}-{nonce}", std::process::id()));
        fs::create_dir(&folder).map_err(|e| e.to_string())?;
        let path = folder.join("skin.ron");
        fs::write(
            &path,
            include_str!("../../../tests/fixtures/board-geometry.ron"),
        )
        .map_err(|e| e.to_string())?;
        let doc = Document::open(&path)?;
        Ok((folder, doc))
    }

    #[test]
    fn edits_export_and_gestures_undo_as_one_operation() -> Result<(), String> {
        let (folder, mut doc) = fixture()?;
        let source = fs::read_to_string(&doc.path).map_err(|e| e.to_string())?;
        let original = doc.skin.clone();
        let target = Target::Marker(0, 0);
        let mut properties = target
            .properties(doc.skin.plates.first().ok_or("missing plate")?)
            .ok_or("missing marker")?;
        doc.begin_gesture();
        properties.bounds.x += 1.0;
        properties.angle = Some(17.0);
        doc.change(0, target, properties)?;
        properties.bounds.x += 1.0;
        doc.change(0, target, properties)?;
        doc.finish_gesture();
        let edited = doc.skin.clone();
        assert!(doc.dirty());
        assert_eq!(Skin::parse_raw(&doc.text()?)?, edited);
        doc.undo();
        assert_eq!(doc.skin, original);
        assert!(!doc.dirty());
        doc.redo();
        assert_eq!(doc.skin, edited);
        let backup = doc.save()?;
        assert!(!doc.dirty());
        let reloaded = Document::open(&doc.path)?;
        assert_eq!(reloaded.skin, edited);
        assert_eq!(
            fs::read_to_string(backup.first().ok_or("missing backup")?)
                .map_err(|e| e.to_string())?,
            source
        );
        fs::remove_dir_all(folder).map_err(|e| e.to_string())?;
        Ok(())
    }

    #[test]
    fn workspace_edits_are_separate_persistent_and_undoable() -> Result<(), String> {
        let (folder, mut doc) = fixture()?;
        let source = fs::read_to_string(&doc.path).map_err(|e| e.to_string())?;
        let item = WorkspaceItem {
            file: "pieces/tokens/focus.png".into(),
            center: (-12.0, 34.0),
            angle: 90.0,
        };
        assert_eq!(doc.workspace, []);
        doc.edit_workspace(|_, workspace| workspace.push(item.clone()))?;
        assert!(doc.dirty());
        assert!(!doc.text()?.contains("workspace"));
        doc.undo();
        assert_eq!(doc.workspace, []);
        assert!(!doc.dirty());
        doc.redo();
        assert_eq!(doc.workspace, std::slice::from_ref(&item));
        assert_eq!(doc.save()?, Vec::<PathBuf>::new());
        assert!(!doc.dirty());
        assert_eq!(
            fs::read_to_string(&doc.path).map_err(|e| e.to_string())?,
            source
        );
        assert_eq!(
            Document::open(&doc.path)?.workspace,
            std::slice::from_ref(&item)
        );

        let workspace_path = folder.join(".workspace.ron");
        let original_workspace = fs::read_to_string(&workspace_path).map_err(|e| e.to_string())?;
        doc.begin_gesture();
        doc.edit_workspace(|_, workspace| {
            if let Some(item) = workspace.first_mut() {
                item.center = (100.0, 200.0);
            }
        })?;
        doc.edit_workspace(|_, workspace| {
            if let Some(item) = workspace.first_mut() {
                item.angle = 180.0;
            }
        })?;
        doc.finish_gesture();
        let edited = doc.workspace.clone();
        doc.undo();
        assert_eq!(doc.workspace, [item]);
        doc.redo();
        assert_eq!(doc.workspace, edited);
        let backups = doc.save()?;
        assert_eq!(backups.len(), 1);
        assert_eq!(
            fs::read_to_string(backups.first().ok_or("missing workspace backup")?)
                .map_err(|e| e.to_string())?,
            original_workspace
        );
        assert_eq!(Document::open(&doc.path)?.workspace, edited);
        doc.edit_workspace(|_, workspace| workspace.clear())?;
        doc.save()?;
        assert_eq!(Document::open(&doc.path)?.workspace, []);
        assert_eq!(
            fs::read_to_string(&doc.path).map_err(|e| e.to_string())?,
            source
        );
        fs::remove_dir_all(folder).map_err(|e| e.to_string())?;
        Ok(())
    }

    #[test]
    fn workspace_external_changes_block_saving_both_files() -> Result<(), String> {
        let (folder, mut doc) = fixture()?;
        let source = fs::read_to_string(&doc.path).map_err(|e| e.to_string())?;
        doc.component_size(ComponentKind::Focus, 45.0, 45.0)?;
        let workspace_path = folder.join(".workspace.ron");
        fs::write(&workspace_path, "Workspace(items: [])").map_err(|e| e.to_string())?;
        assert!(doc.save().is_err_and(|e| e.contains("changed outside")));
        assert_eq!(
            fs::read_to_string(&doc.path).map_err(|e| e.to_string())?,
            source
        );
        let mut reopened = Document::open(&doc.path)?;
        reopened.component_size(ComponentKind::Focus, 45.0, 45.0)?;
        fs::remove_file(&workspace_path).map_err(|e| e.to_string())?;
        assert!(
            reopened
                .save()
                .is_err_and(|e| e.contains("changed outside"))
        );
        assert_eq!(
            fs::read_to_string(&doc.path).map_err(|e| e.to_string())?,
            source
        );
        fs::remove_dir_all(folder).map_err(|e| e.to_string())?;
        Ok(())
    }

    #[test]
    fn invalid_workspaces_are_rejected_without_affecting_skin_data() -> Result<(), String> {
        let (folder, mut doc) = fixture()?;
        let source = fs::read_to_string(&doc.path).map_err(|e| e.to_string())?;
        assert!(
            doc.edit_workspace(|_, workspace| workspace.push(WorkspaceItem {
                file: "pieces/tokens/focus.png".into(),
                center: (f32::NAN, 1.0),
                angle: 0.0,
            }))
            .is_err()
        );
        assert!(!doc.dirty());
        for invalid in [
            "not RON",
            "Workspace(items: [], unknown: true)",
            "Workspace(items: [WorkspaceItem(file: \"\", center: (0.0, 0.0), angle: 0.0)])",
        ] {
            fs::write(folder.join(".workspace.ron"), invalid).map_err(|e| e.to_string())?;
            assert!(Document::open(&doc.path).is_err_and(|e| e.contains(".workspace.ron")));
            Skin::parse_raw(&source)?.check()?;
            assert_eq!(
                fs::read_to_string(&doc.path).map_err(|e| e.to_string())?,
                source
            );
        }
        fs::remove_dir_all(folder).map_err(|e| e.to_string())?;
        Ok(())
    }

    #[test]
    fn invalid_edits_and_external_changes_do_not_overwrite_source() -> Result<(), String> {
        let (folder, mut doc) = fixture()?;
        let original = doc.skin.clone();
        let target = Target::Anchor(0);
        let mut properties = target
            .properties(doc.skin.plates.first().ok_or("missing plate")?)
            .ok_or("missing anchor")?;
        properties.bounds.x = f32::NAN;
        assert!(doc.change(0, target, properties).is_err());
        assert_eq!(doc.skin, original);
        fs::write(&doc.path, "externally edited").map_err(|e| e.to_string())?;
        assert!(doc.save().is_err());
        assert_eq!(
            fs::read_to_string(&doc.path).map_err(|e| e.to_string())?,
            "externally edited"
        );
        assert_eq!(fs::read_dir(&folder).map_err(|e| e.to_string())?.count(), 1);
        fs::remove_dir_all(folder).map_err(|e| e.to_string())?;
        Ok(())
    }

    #[test]
    fn indicator_supply_positions_and_fault_spaces_survive_export() -> Result<(), String> {
        let (folder, mut doc) = fixture()?;
        let main = doc.skin.plates.first_mut().ok_or("missing main board")?;
        let axis = main
            .anchors
            .iter()
            .position(|(anchor, _)| *anchor == Anchor::Axis)
            .ok_or("missing axis")?;
        for target in [Target::Anchor(axis), Target::SupplyPosition(0, 0)] {
            let mut p = target
                .properties(doc.skin.plates.first().ok_or("missing main board")?)
                .ok_or("missing target")?;
            p.bounds.x += 1.25;
            doc.change(0, target, p)?;
            assert_eq!(
                target.properties(doc.skin.plates.first().ok_or("missing main board")?),
                Some(p)
            );
        }
        let fault_board = doc
            .skin
            .plates
            .iter()
            .position(|p| p.board == Board::Faults)
            .ok_or("missing faults board")?;
        let mut p = Target::FaultSlot(0)
            .properties(
                doc.skin
                    .plates
                    .get(fault_board)
                    .ok_or("missing fault board")?,
            )
            .ok_or("missing fault rectangle")?;
        p.bounds.y += 4.0;
        doc.change(fault_board, Target::FaultSlot(0), p)?;
        assert_eq!(Skin::parse_raw(&doc.text()?)?, doc.skin);
        fs::remove_dir_all(folder).map_err(|e| e.to_string())?;
        Ok(())
    }

    #[test]
    fn out_of_board_geometry_validates_and_exports() -> Result<(), String> {
        let (folder, mut doc) = fixture()?;
        let axis = doc
            .skin
            .plates
            .first()
            .ok_or("missing board")?
            .anchors
            .iter()
            .position(|(a, _)| *a == Anchor::Axis)
            .ok_or("missing axis")?;
        for target in [
            Target::Anchor(axis),
            Target::Marker(0, 0),
            Target::SupplyPosition(0, 0),
        ] {
            let mut p = target
                .properties(doc.skin.plates.first().ok_or("missing board")?)
                .ok_or("missing target")?;
            p.bounds.x = -20.0;
            p.bounds.y = 900.0;
            doc.check_change(0, target, p)?;
            doc.change(0, target, p)?;
        }
        assert_eq!(Skin::parse_raw(&doc.text()?)?, doc.skin);
        let faults = doc
            .skin
            .plates
            .iter()
            .find(|p| p.board == Board::Faults)
            .ok_or("missing fault board")?;
        let cell = faults
            .anchors
            .iter()
            .position(|(a, _)| {
                matches!(
                    a,
                    Anchor::ModuleCell(glide_path_rules::ModuleTag::SystemFaults, _)
                )
            })
            .ok_or("missing alarm cell")?;
        assert_eq!(Target::Anchor(cell).art(faults), Some(ArtKey::Fault(None)));
        assert_eq!(
            Target::FaultSlot(0).art(faults),
            Some(ArtKey::Die(Seat::Captain, 2))
        );
        fs::remove_dir_all(folder).map_err(|e| e.to_string())?;
        Ok(())
    }

    #[test]
    fn axis_step_is_saved_validated_and_undoable_without_changing_wind() -> Result<(), String> {
        let (folder, mut doc) = fixture()?;
        let main = doc.skin.plates.first().ok_or("missing Main")?;
        let target = Target::Anchor(
            main.anchors
                .iter()
                .position(|(a, _)| *a == Anchor::Axis)
                .ok_or("missing Axis")?,
        );
        let original = target.properties(main).ok_or("missing properties")?;
        let mut p = original;
        p.step = Some(27.5);
        doc.change(0, target, p)?;
        assert_eq!(
            doc.skin.plates.first().ok_or("Main")?.layout().axis_step,
            27.5
        );
        doc.undo();
        assert_eq!(
            target.properties(doc.skin.plates.first().ok_or("Main")?),
            Some(original)
        );
        doc.redo();
        doc.save()?;
        let loaded = Document::open(&doc.path)?;
        assert_eq!(
            loaded.skin.plates.first().ok_or("Main")?.layout().axis_step,
            27.5
        );
        for invalid in [0.0, -25.0, 361.0, f32::NAN, f32::INFINITY] {
            p.step = Some(invalid);
            assert!(doc.check_change(0, target, p).is_err());
        }
        let wind = loaded
            .skin
            .plates
            .iter()
            .find(|p| p.board == Board::Wind)
            .ok_or("missing Wind")?;
        let plane = Target::Anchor(
            wind.anchors
                .iter()
                .position(|(a, _)| *a == Anchor::WindPlane)
                .ok_or("missing plane")?,
        );
        assert_eq!(plane.properties(wind).ok_or("plane")?.step, None);
        assert_eq!(plane.preview_step(wind), 18.0);
        let mut invalid_wind = wind.clone();
        invalid_wind.axis_step = Some(25.0);
        assert!(invalid_wind.check().is_err());
        fs::remove_dir_all(folder).map_err(|e| e.to_string())?;
        Ok(())
    }

    #[test]
    fn marker_rotation_is_normalized_for_inspection_edits_and_export() -> Result<(), String> {
        let (folder, mut doc) = fixture()?;
        let target = Target::Marker(0, 0);
        let main = doc.skin.plates.first_mut().ok_or("Main")?;
        main.track_rotations.push((Track::LowDrag, vec![-25.0; 11]));
        let mut p = target.properties(main).ok_or("marker")?;
        assert_eq!(p.angle, Some(335.0));
        for (angle, expected) in [(-385.0, 335.0), (360.0, 0.0), (725.5, 5.5)] {
            p.angle = Some(angle);
            doc.change(0, target, p)?;
            assert_eq!(
                target
                    .properties(doc.skin.plates.first().ok_or("Main")?)
                    .ok_or("marker")?
                    .angle,
                Some(expected)
            );
            let exported = Skin::parse_raw(&doc.text()?)?;
            assert_eq!(
                exported
                    .plates
                    .first()
                    .ok_or("Main")?
                    .track_rotations
                    .first()
                    .ok_or("angles")?
                    .1
                    .first(),
                Some(&expected)
            );
        }
        fs::remove_dir_all(folder).map_err(|e| e.to_string())?;
        Ok(())
    }

    #[test]
    fn optional_module_origins_are_added_once_exported_and_undoable() -> Result<(), String> {
        let (folder, mut doc) = fixture()?;
        let original = doc.skin.clone();
        let main = doc.skin.plates.first().ok_or("Main")?;
        assert_eq!(
            targets(main)
                .iter()
                .filter(|t| matches!(t, Target::Origin(_)))
                .count(),
            5
        );
        for board in Board::MODULES {
            let target = Target::Origin(board);
            let mut p = target
                .properties(doc.skin.plates.first().ok_or("Main")?)
                .ok_or("origin")?;
            assert!(!doc.dirty());
            p.bounds.x = -321.0;
            p.bounds.y = 987.0;
            doc.change(0, target, p)?;
            p.bounds.x = -300.0;
            doc.change(0, target, p)?;
            let main = doc.skin.plates.first().ok_or("Main")?;
            assert_eq!(
                main.anchors
                    .iter()
                    .filter(|(a, _)| Some(*a) == board.origin())
                    .count(),
                1
            );
            assert_eq!(
                target.properties(main).ok_or("origin")?.bounds,
                Rect::new(-300.0, 987.0, 1.0, 1.0)
            );
            let parsed = Skin::parse_raw(&doc.text()?)?;
            assert_eq!(
                parsed
                    .plates
                    .first()
                    .ok_or("Main")?
                    .layout()
                    .get(board.origin().ok_or("origin")?)
                    .ok_or("position")?
                    .x,
                -300.0
            );
            doc.undo();
            doc.undo();
            assert_eq!(doc.skin, original);
        }
        let mut invalid = doc.skin.clone();
        invalid
            .plates
            .first_mut()
            .ok_or("Main")?
            .anchors
            .push((Anchor::ModuleOrigin(Board::Main), (0.0, 0.0, 1.0, 1.0)));
        assert!(invalid.check().is_err());
        let wind = invalid
            .plates
            .iter_mut()
            .find(|p| p.board == Board::Wind)
            .ok_or("Wind")?;
        wind.anchors
            .push((Anchor::ModuleOrigin(Board::Fuel), (0.0, 0.0, 1.0, 1.0)));
        assert!(wind.check().is_err());
        fs::remove_dir_all(folder).map_err(|e| e.to_string())?;
        Ok(())
    }
}
