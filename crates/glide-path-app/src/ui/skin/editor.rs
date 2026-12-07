//! Authored skin geometry, reversible edits, and conflict-checked file saving.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use glide_path_rules::Seat;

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
    SupplyArea(usize),
    SupplyPosition(usize, usize),
    FaultSlot(usize),
    Origin(Board),
}

/// The selected rectangle's editable properties in reference-canvas coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Properties {
    pub(crate) bounds: Rect,
    pub(crate) angle: Option<f32>,
    pub(crate) pivot: Option<(f32, f32)>,
    pub(crate) step: Option<f32>,
}

impl Target {
    fn point_id(self, plate: &PlateDef) -> Option<PointId> {
        match self {
            Self::Anchor(i) if !self.is_area(plate) && !self.supports_pivot(plate) => {
                Some(PointId::Anchor(plate.anchors.get(i)?.0))
            }
            Self::SupplyPosition(i, n) => Some(PointId::Supply(plate.supplies.get(i)?.0, n)),
            Self::FaultSlot(i) => Some(PointId::FaultSlot(i)),
            _ => None,
        }
    }

    pub(crate) fn is_area(self, plate: &PlateDef) -> bool {
        match self {
            Self::SupplyArea(_) => true,
            Self::Anchor(index) => plate
                .anchors
                .get(index)
                .is_some_and(|(anchor, _)| anchor_is_area(*anchor)),
            _ => false,
        }
    }

    pub(crate) fn label(self, plate: &PlateDef) -> String {
        match self {
            Self::Anchor(i) => plate.anchors.get(i).map(|(a, _)| match a {
                Anchor::Slot(id) => format!("{id} die space"),
                Anchor::SlotLight(id) => format!("{id} light"),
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
            Self::SupplyArea(i) => plate
                .supplies
                .get(i)
                .map(|(k, _)| format!("{k:?} fallback area")),
            Self::SupplyPosition(i, n) => plate
                .supplies
                .get(i)
                .map(|(k, _)| format!("{k:?} token {}", n + 1)),
            Self::FaultSlot(i) => Some(format!("Fault die space {}", i + 1)),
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
            Self::SupplyArea(_) => None,
            Self::Origin(board) => Some(ArtKey::Plate(board)),
        }
    }

    pub(crate) fn properties(self, plate: &PlateDef) -> Option<Properties> {
        let bounds = match self {
            Self::Anchor(i) => plate.anchors.get(i)?.1,
            Self::Marker(i, n) => *plate.tracks.get(i)?.1.get(n)?,
            Self::SupplyArea(i) => plate.supplies.get(i)?.1.area,
            Self::SupplyPosition(i, n) => *plate.supplies.get(i)?.1.positions.get(n)?,
            Self::FaultSlot(i) => *plate.fault_slots.get(i)?,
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
        let pivot = if let Self::Anchor(i) = self {
            let anchor = plate.anchors.get(i)?.0;
            if matches!(anchor, Anchor::Axis | Anchor::WindPlane) {
                plate
                    .pivots
                    .iter()
                    .find(|(a, _)| *a == anchor)
                    .map(|(_, point)| *point)
            } else {
                None
            }
        } else {
            None
        };
        Some(Properties {
            bounds: Rect::new(bounds.0, bounds.1, bounds.2, bounds.3),
            angle: angle.map(wrap_rotation),
            pivot,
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
                    if !plate.track_rotations.iter().any(|(k, _)| k == kind) {
                        plate.track_rotations.push((*kind, vec![0.0; boxes.len()]));
                    }
                    let (_, angles) = plate
                        .track_rotations
                        .iter_mut()
                        .find(|(k, _)| k == kind)
                        .ok_or_else(missing)?;
                    *angles.get_mut(n).ok_or_else(missing)? = wrap_rotation(angle);
                }
            }
            Self::SupplyArea(i) => plate.supplies.get_mut(i).ok_or_else(missing)?.1.area = bounds,
            Self::SupplyPosition(i, n) => {
                *plate
                    .supplies
                    .get_mut(i)
                    .ok_or_else(missing)?
                    .1
                    .positions
                    .get_mut(n)
                    .ok_or_else(missing)? = bounds;
            }
            Self::FaultSlot(i) => *plate.fault_slots.get_mut(i).ok_or_else(missing)? = bounds,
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
        if let Self::Anchor(i) = self {
            let anchor = plate.anchors.get(i).ok_or_else(missing)?.0;
            if self.supports_pivot(plate) {
                if let Some(point) = properties.pivot {
                    if let Some((_, pivot)) = plate.pivots.iter_mut().find(|(a, _)| *a == anchor) {
                        *pivot = point;
                    } else {
                        plate.pivots.push((anchor, point));
                    }
                } else {
                    plate.pivots.retain(|(a, _)| *a != anchor);
                }
            }
        }
        Ok(())
    }

    pub(crate) fn supports_pivot(self, plate: &PlateDef) -> bool {
        matches!(self.art(plate), Some(ArtKey::Axis | ArtKey::WindPlane))
    }

    pub(crate) fn preview_step(self, plate: &PlateDef) -> f32 {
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
    for (i, (_, region)) in plate.supplies.iter().enumerate() {
        result.push(Target::SupplyArea(i));
        result.extend((0..region.positions.len()).map(|n| Target::SupplyPosition(i, n)));
    }
    result.extend((0..plate.fault_slots.len()).map(Target::FaultSlot));
    if plate.board == Board::Main {
        result.extend(Board::MODULES.into_iter().map(Target::Origin));
    }
    result
}

/// The source document remains separate from decoded images and fallback layers.
#[derive(Debug)]
pub(crate) struct Document {
    pub(crate) path: PathBuf,
    pub(crate) skin: Skin,
    saved: Skin,
    source: String,
    undo: Vec<Skin>,
    redo: Vec<Skin>,
    gesture: Option<Skin>,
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
            let size = match key {
                ArtKey::ApproachTrack(index) | ArtKey::AltitudeTrack(index) => {
                    let (id_kind, id) = skin.ids.get(index).ok_or("invalid artwork identity")?;
                    let track_kind =
                        super::track::Kind::from_id(*id_kind).ok_or("missing track kind")?;
                    let (reference_width, reference_pitch) =
                        skin.track_definition(track_kind, id)?.family_size();
                    (width, reference_pitch * width / reference_width)
                }
                _ => (width, height),
            };
            skin.component_sizes.push((kind, size));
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
        initialize_supply_positions(&mut skin)?;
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
        let mut skin = Skin::parse_raw(&source)?;
        initialize_supply_positions(&mut skin)?;
        if skin.plates.is_empty() {
            return Err(
                "This initial editor needs an existing skin with board geometry in plates"
                    .to_owned(),
            );
        }
        let mut document = Self {
            path,
            saved: skin.clone(),
            skin,
            source,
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
        self.skin != self.saved
    }

    pub(crate) fn set_context(&mut self, source: &Skin) {
        let sizes = &source.component_sizes;
        self.skin.inherited_sizes.clone_from(sizes);
        self.saved.inherited_sizes.clone_from(sizes);
        for snapshot in self
            .undo
            .iter_mut()
            .chain(&mut self.redo)
            .chain(self.gesture.iter_mut())
        {
            snapshot.inherited_sizes.clone_from(sizes);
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
        if let Some((x, y)) = properties.pivot {
            properties.pivot = Some((x * properties.bounds.w, y * properties.bounds.h));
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
        if let Some((x, y)) = stored.pivot {
            stored.pivot = Some((x / properties.bounds.w, y / properties.bounds.h));
        }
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
        let mut candidate = self.skin.clone();
        change(&mut candidate);
        candidate.check()?;
        self.replace(candidate);
        Ok(())
    }

    fn replace(&mut self, candidate: Skin) {
        if candidate != self.skin {
            if self.gesture.is_none() {
                self.undo.push(self.skin.clone());
                self.redo.clear();
            }
            self.skin = candidate;
        }
    }

    pub(crate) fn begin_gesture(&mut self) {
        self.gesture = Some(self.skin.clone());
    }

    pub(crate) fn finish_gesture(&mut self) {
        if let Some(before) = self.gesture.take()
            && before != self.skin
        {
            self.undo.push(before);
            self.redo.clear();
        }
    }

    pub(crate) fn undo(&mut self) {
        self.finish_gesture();
        if let Some(previous) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.skin, previous));
        }
    }

    pub(crate) fn redo(&mut self) {
        self.finish_gesture();
        if let Some(next) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.skin, next));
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
        if roundtrip != authored {
            return Err("Skin export did not round-trip the authored document".to_owned());
        }
        Ok(format!("{text}\n"))
    }

    pub(crate) fn save(&mut self) -> Result<PathBuf, String> {
        self.finish_gesture();
        let text = self.text()?;
        let current = fs::read_to_string(&self.path)
            .map_err(|e| format!("cannot reread {}: {e}", self.path.display()))?;
        if current != self.source {
            return Err("skin.ron changed outside the editor; reopen it before saving".to_owned());
        }
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| format!("cannot timestamp backup: {e}"))?
            .as_nanos();
        let backup = self.path.with_extension(format!("ron.{nonce}.bak"));
        let temporary = self.path.with_extension(format!("ron.{nonce}.tmp"));
        write_new(&backup, self.source.as_bytes())?;
        if let Err(error) = write_new(&temporary, text.as_bytes()).and_then(|()| {
            fs::rename(&temporary, &self.path)
                .map_err(|e| format!("cannot replace {}: {e}", self.path.display()))
        }) {
            let cleanup = match fs::remove_file(&temporary) {
                Ok(()) => String::new(),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
                Err(e) => format!("; cannot remove {}: {e}", temporary.display()),
            };
            return Err(format!(
                "{error}{cleanup}; original backup: {}",
                backup.display()
            ));
        }
        self.source = text;
        self.saved = self.skin.clone();
        Ok(backup)
    }
}

fn initialize_supply_positions(skin: &mut Skin) -> Result<(), String> {
    skin.check()?;
    for plate in &mut skin.plates {
        for (_, region) in &mut plate.supplies {
            region.initialize_positions()?;
        }
    }
    skin.check()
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
        assert_eq!(
            doc.skin.component_size(ComponentKind::PlayerDie),
            (2.0, 2.0)
        );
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
        doc.component_size(ComponentKind::PlayerDie, 23.0, 29.0)?;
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
            ("Skin(version: 5)", "unsupported skin version"),
            ("Skin(version: 7)", "unsupported skin version"),
            ("Skin(version: 6, unknown: true)", "Unexpected field"),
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
    fn empty_supplies_expose_six_editable_shared_size_positions_and_preserve_saved_edits()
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
            fs::read_to_string(backup).map_err(|e| e.to_string())?,
            source
        );
        assert_eq!(Document::open(&doc.path)?.skin, edited);
        fs::remove_dir_all(folder).map_err(|e| e.to_string())?;
        Ok(())
    }

    #[test]
    fn point_rotation_and_component_relative_pivot_round_trip() -> Result<(), String> {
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
        let pivot = doc
            .properties(0, axis)
            .ok_or("axis")?
            .pivot
            .ok_or("pivot")?;
        assert_eq!(pivot, (100.0, 50.0));
        doc.component_size(ComponentKind::Axis, 400.0, 200.0)?;
        assert_eq!(
            doc.properties(0, axis).ok_or("axis")?.pivot,
            Some((200.0, 100.0))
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
            doc.properties(0, axis).ok_or("axis")?.pivot,
            Some((200.0, 100.0))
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
            .push((ComponentKind::PlayerDie, (81.0, 62.0)));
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
        assert!(!exported.contains("PlayerDie"));
        doc.component_size(ComponentKind::PlayerDie, 40.0, 50.0)?;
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
        fs::write(
            default.join("skin.ron"),
            fixture.replace(
                "Skin(version: 6, plates:",
                "Skin(version: 6, component_sizes: [(PlayerDie, (77, 66))], plates:",
            ),
        )
        .map_err(|e| e.to_string())?;
        fs::write(custom.join("skin.ron"), fixture).map_err(|e| e.to_string())?;
        let doc = Document::open(&custom.join("skin.ron"))?;
        assert_eq!(
            doc.skin.component_size(ComponentKind::PlayerDie),
            (77.0, 66.0)
        );
        assert!(!doc.dirty());
        assert!(!doc.text()?.contains("PlayerDie"));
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
            fs::read_to_string(&backup).map_err(|e| e.to_string())?,
            source
        );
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
        properties.bounds.w = -10.0;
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
    fn pivots_supply_positions_and_fault_spaces_survive_export() -> Result<(), String> {
        let (folder, mut doc) = fixture()?;
        let main = doc.skin.plates.first_mut().ok_or("missing main board")?;
        main.supplies
            .first_mut()
            .ok_or("missing supply")?
            .1
            .positions
            .push((44.5, 744.5, 1.0, 1.0));
        let axis = main
            .anchors
            .iter()
            .position(|(anchor, _)| *anchor == Anchor::Axis)
            .ok_or("missing axis")?;
        for target in [
            Target::Anchor(axis),
            Target::SupplyArea(0),
            Target::SupplyPosition(0, 0),
        ] {
            let mut p = target
                .properties(doc.skin.plates.first().ok_or("missing main board")?)
                .ok_or("missing target")?;
            p.bounds.x += 1.25;
            if let Some((x, y)) = p.pivot {
                p.pivot = Some((x + 2.5, y - 3.0));
            }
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
    fn out_of_board_geometry_and_external_pivots_validate_export_and_reset() -> Result<(), String> {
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
            Target::SupplyArea(0),
        ] {
            let mut p = target
                .properties(doc.skin.plates.first().ok_or("missing board")?)
                .ok_or("missing target")?;
            p.bounds.x = -20.0;
            p.bounds.y = 900.0;
            if target == Target::Anchor(axis) {
                p.pivot = Some((-100.0, 500.0));
            }
            doc.check_change(0, target, p)?;
            doc.change(0, target, p)?;
        }
        assert_eq!(Skin::parse_raw(&doc.text()?)?, doc.skin);
        let layout = doc.skin.plates.first().ok_or("missing board")?.layout();
        assert_eq!(layout.pivot(Anchor::Axis), Some((-100.0, 500.0)));
        let mut p = Target::Anchor(axis)
            .properties(doc.skin.plates.first().ok_or("missing board")?)
            .ok_or("missing axis")?;
        p.pivot = None;
        doc.change(0, Target::Anchor(axis), p)?;
        assert_eq!(
            doc.skin
                .plates
                .first()
                .ok_or("missing board")?
                .layout()
                .pivot(Anchor::Axis),
            None
        );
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
