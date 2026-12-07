//! Authored skin geometry, reversible edits, and conflict-checked file saving.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use glide_path_rules::Seat;

use super::Skin;
use super::TokenKind;
use super::geometry::{PlateDef, Supply, Track};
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
            None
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
                "This initial editor needs an existing skin with board geometry in plates"
                    .to_owned(),
            );
        }
        Ok(Self {
            path,
            saved: skin.clone(),
            skin,
            source,
            undo: Vec::new(),
            redo: Vec::new(),
            gesture: None,
        })
    }

    pub(crate) fn dirty(&self) -> bool {
        self.skin != self.saved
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
        target.set(
            candidate.plates.get_mut(board).ok_or("Missing board")?,
            properties,
        )?;
        candidate.check()?;
        Ok(candidate)
    }

    pub(crate) fn scale(&mut self, board: usize, scale: f32) -> Result<(), String> {
        let mut candidate = self.skin.clone();
        candidate
            .plates
            .get_mut(board)
            .ok_or("Missing board")?
            .scale = scale;
        candidate.check()?;
        self.replace(candidate);
        Ok(())
    }

    pub(crate) fn token_scale(&mut self, kind: TokenKind, scale: f32) -> Result<(), String> {
        let mut candidate = self.skin.clone();
        if let Some((_, current)) = candidate
            .token_scales
            .iter_mut()
            .find(|(token, _)| *token == kind)
        {
            *current = scale;
        } else {
            candidate.token_scales.push((kind, scale));
        }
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
        if roundtrip != self.skin {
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
    fn token_scales_roundtrip_save_and_undo_without_resizing_spaces() -> Result<(), String> {
        let (folder, mut doc) = fixture()?;
        let plates = doc.skin.plates.clone();
        assert_eq!(doc.skin.token_scale(TokenKind::Trainee), 1.0);
        doc.token_scale(TokenKind::Trainee, 85.0 / 55.0)?;
        doc.undo();
        assert_eq!(doc.skin.token_scale(TokenKind::Trainee), 1.0);
        doc.redo();
        assert_eq!(doc.skin.token_scale(TokenKind::Trainee), 85.0 / 55.0);
        for invalid in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert!(doc.token_scale(TokenKind::Trainee, invalid).is_err());
            assert_eq!(doc.skin.token_scale(TokenKind::Trainee), 85.0 / 55.0);
        }
        doc.token_scale(TokenKind::FuelLeak, 0.75)?;
        doc.save()?;
        let loaded = Document::open(&doc.path)?;
        assert_eq!(loaded.skin, doc.skin);
        assert_eq!(loaded.skin.plates, plates);
        doc.token_scale(TokenKind::Trainee, 85.0 / 55.0)?;
        assert!(!doc.dirty());
        doc.token_scale(TokenKind::Trainee, 1.0)?;
        assert_eq!(doc.skin.token_scale(TokenKind::Trainee), 1.0);
        assert_eq!(doc.skin.token_scale(TokenKind::FuelLeak), 0.75);
        fs::remove_dir_all(folder).map_err(|e| e.to_string())?;
        Ok(())
    }

    fn fixture() -> Result<(PathBuf, Document), String> {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos();
        let folder =
            std::env::temp_dir().join(format!("glide-skin-editor-{}-{nonce}", std::process::id()));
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
            Skin::parse_raw(&fs::read_to_string(&backup).map_err(|e| e.to_string())?)?,
            original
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
            .push((30.0, 730.0, 30.0, 30.0));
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
        assert_eq!(layout.pivot(Anchor::Axis), Some((-80.0, 400.0)));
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
                -240.0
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
