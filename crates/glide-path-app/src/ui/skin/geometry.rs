//! Reference-canvas geometry for the illustrated control and module boards.

use glide_path_rules::{CockpitView, ModuleTag, Panel, SlotId, StationKind};
use serde::{Deserialize, Serialize};

use crate::ui::art::{Anchor, Board};
use crate::ui::layout::{BoardLayout, Rect, main_station};

type BoxDef = (f32, f32, f32, f32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub(super) enum Track {
    LowDrag,
    HighDrag,
    Brakes,
    Fuel,
    Icy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub(super) enum Supply {
    Focus,
    Retry,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Region {
    pub(super) area: BoxDef,
    size: f32,
    columns: usize,
    fill: f32,
    #[serde(default)]
    pub(super) positions: Vec<BoxDef>,
}

/// Coordinates use the reference canvas, regardless of the image's pixel dimensions.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PlateDef {
    pub(crate) board: Board,
    pub(crate) width: f32,
    pub(crate) height: f32,
    #[serde(default = "one")]
    pub(crate) scale: f32,
    /// Degrees per tilt position, authored only on the main board.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) axis_step: Option<f32>,
    pub(crate) anchors: Vec<(Anchor, BoxDef)>,
    #[serde(default)]
    pub(super) tracks: Vec<(Track, Vec<BoxDef>)>,
    #[serde(default)]
    pub(super) track_rotations: Vec<(Track, Vec<f32>)>,
    #[serde(default)]
    pub(super) supplies: Vec<(Supply, Region)>,
    #[serde(default)]
    pub(super) fault_slots: Vec<BoxDef>,
    /// Points are relative to the anchor rectangle, not the board.
    #[serde(default)]
    pub(super) pivots: Vec<(Anchor, (f32, f32))>,
}

const fn one() -> f32 {
    1.0
}

pub(crate) const fn illustrated(board: Board) -> bool {
    matches!(
        board,
        Board::Main | Board::Fuel | Board::Trainee | Board::Icy | Board::Faults | Board::Wind
    )
}

fn rect((x, y, w, h): BoxDef, scale: f32) -> Rect {
    Rect::new(x * scale, y * scale, w * scale, h * scale)
}

fn valid_rect(bounds: BoxDef, scale: f32) -> bool {
    let (x, y, w, h) = bounds;
    [x, y, w, h, x + w, y + h]
        .iter()
        .all(|v| v.is_finite() && (v * scale).is_finite())
        && w > 0.0
        && h > 0.0
}

impl PlateDef {
    pub(crate) fn layout(&self) -> BoardLayout {
        let anchors: Vec<_> = self
            .anchors
            .iter()
            .map(|(a, r)| (*a, rect(*r, self.scale)))
            .collect();
        let mut layout = BoardLayout::plate(
            self.board,
            self.width * self.scale,
            self.height * self.scale,
            &anchors,
        );
        layout.axis_step = self
            .axis_step
            .unwrap_or(crate::ui::layout::DEFAULT_AXIS_STEP);
        for (anchor, (x, y)) in &self.pivots {
            layout.set_pivot(*anchor, (x * self.scale, y * self.scale));
        }
        layout
    }

    pub(super) fn check(&self) -> Result<(), String> {
        if self.axis_step.is_some_and(|step| {
            self.board != Board::Main || !step.is_finite() || step <= 0.0 || step > 360.0
        }) {
            return Err(
                "axis_step is only supported on Main and must be in (0, 360] degrees".into(),
            );
        }
        if ![self.width, self.height, self.scale]
            .iter()
            .all(|v| v.is_finite() && *v > 0.0)
            || !(self.width * self.scale).is_finite()
            || !(self.height * self.scale).is_finite()
            || self.width * self.scale <= 0.0
            || self.height * self.scale <= 0.0
        {
            return Err("dimensions and scale must be finite and positive".into());
        }
        for (i, (anchor, bounds)) in self.anchors.iter().enumerate() {
            if self.anchors.iter().skip(i + 1).any(|(a, _)| a == anchor) {
                return Err(format!("{anchor:?} is listed twice"));
            }
            if *anchor == Anchor::Board || !valid_rect(*bounds, self.scale) {
                return Err(format!("{anchor:?} has invalid geometry or is reserved"));
            }
        }
        for (i, (kind, boxes)) in self.tracks.iter().enumerate() {
            if self.tracks.iter().skip(i + 1).any(|(k, _)| k == kind) {
                return Err(format!("{kind:?} track is listed twice"));
            }
            if boxes.iter().any(|b| !valid_rect(*b, self.scale)) {
                return Err(format!("{kind:?} track has invalid rectangle geometry"));
            }
        }
        for (i, (kind, angles)) in self.track_rotations.iter().enumerate() {
            if self
                .track_rotations
                .iter()
                .skip(i + 1)
                .any(|(k, _)| k == kind)
                || !self
                    .tracks
                    .iter()
                    .any(|(k, boxes)| k == kind && boxes.len() == angles.len())
                || angles.iter().any(|angle| !angle.is_finite())
            {
                return Err(format!(
                    "{kind:?} track rotations must match its positions and be finite"
                ));
            }
        }
        for (i, (kind, region)) in self.supplies.iter().enumerate() {
            if self.supplies.iter().skip(i + 1).any(|(k, _)| k == kind) {
                return Err(format!("{kind:?} supply is listed twice"));
            }
            if !valid_rect(region.area, self.scale)
                || !region.size.is_finite()
                || region.size <= 0.0
                || region.columns == 0
                || region.columns > 255
                || !region.fill.is_finite()
                || !(0.0 < region.fill && region.fill <= 1.0)
                || region
                    .positions
                    .iter()
                    .any(|bounds| !valid_rect(*bounds, self.scale))
            {
                return Err(format!("{kind:?} supply has invalid geometry"));
            }
        }
        if self.fault_slots.iter().any(|b| !valid_rect(*b, self.scale)) {
            return Err("fault slot has invalid geometry".into());
        }
        for (i, (anchor, (x, y))) in self.pivots.iter().enumerate() {
            if self.pivots.iter().skip(i + 1).any(|(a, _)| a == anchor) {
                return Err(format!("{anchor:?} pivot is listed twice"));
            }
            let bounds = if *anchor == Anchor::Board {
                Some((self.width, self.height))
            } else {
                self.anchors
                    .iter()
                    .find(|(a, _)| a == anchor)
                    .map(|(_, (_, _, w, h))| (*w, *h))
            };
            if !matches!(
                (self.board, anchor),
                (Board::Main, Anchor::Axis) | (Board::Wind, Anchor::WindPlane | Anchor::Board)
            ) || !bounds.is_some_and(|_| {
                x.is_finite()
                    && y.is_finite()
                    && (x * self.scale).is_finite()
                    && (y * self.scale).is_finite()
            }) {
                return Err(format!("{anchor:?} pivot is invalid"));
            }
        }
        self.check_required()
    }

    fn check_required(&self) -> Result<(), String> {
        if !illustrated(self.board) {
            return Ok(());
        }
        let has = |anchor| self.anchors.iter().any(|(a, _)| *a == anchor);
        let require = |anchor| {
            if has(anchor) {
                Ok(())
            } else {
                Err(format!("missing {anchor:?}"))
            }
        };
        let track = |kind, len| {
            if self
                .tracks
                .iter()
                .any(|(k, b)| *k == kind && b.len() == len)
            {
                Ok(())
            } else {
                Err(format!("{kind:?} track requires {len} positions"))
            }
        };
        match self.board {
            Board::Main => {
                require(Anchor::ApproachWindow)?;
                require(Anchor::DescentWindow)?;
                let layout = self.layout();
                for anchor in [Anchor::ApproachWindow, Anchor::DescentWindow] {
                    if !layout.get(anchor).is_some_and(|r| {
                        (0.01..=1_000_000.0).contains(&r.w) && (0.01..=1_000_000.0).contains(&r.h)
                    }) {
                        return Err(format!(
                            "{anchor:?} dimensions are outside the supported range"
                        ));
                    }
                }
                if layout
                    .get(Anchor::ApproachWindow)
                    .zip(layout.get(Anchor::DescentWindow))
                    .is_some_and(|(a, b)| a.overlaps(&b))
                {
                    return Err("track openings overlap".into());
                }
                for slot in &Panel::base().slots {
                    require(Anchor::Slot(slot.id))?;
                    if matches!(
                        slot.id.station,
                        StationKind::Gear | StationKind::Flaps | StationKind::Brakes
                    ) {
                        require(Anchor::SlotLight(slot.id))?;
                        require(Anchor::SlotSwitch(slot.id, false))?;
                        require(Anchor::SlotSwitch(slot.id, true))?;
                    }
                }
                require(Anchor::Axis)?;
                require(Anchor::IcyOrigin)?;
                for (kind, len) in [
                    (Track::LowDrag, 11),
                    (Track::HighDrag, 11),
                    (Track::Brakes, 7),
                ] {
                    track(kind, len)?;
                }
                for kind in [Supply::Focus, Supply::Retry] {
                    if !self.supplies.iter().any(|(k, _)| *k == kind) {
                        return Err(format!("missing {kind:?} supply"));
                    }
                }
            }
            Board::Fuel => {
                require(Anchor::Slot(SlotId::new(StationKind::Fuel, 0)))?;
                track(Track::Fuel, 22)?;
            }
            Board::Trainee => {
                for i in 0..2 {
                    require(Anchor::Slot(SlotId::new(StationKind::Training, i)))?;
                }
                for i in 0..6 {
                    require(Anchor::ModuleCell(ModuleTag::Trainee, i))?;
                }
            }
            Board::Icy => {
                for i in 0..8 {
                    require(Anchor::Slot(SlotId::new(StationKind::IcyRung, i)))?;
                }
                track(Track::Icy, 5)?;
            }
            Board::Faults => {
                for i in 0..6 {
                    require(Anchor::ModuleCell(ModuleTag::SystemFaults, i))?;
                }
                if self.fault_slots.len() != 6 {
                    return Err("fault board requires six fault slots".into());
                }
            }
            Board::Wind => require(Anchor::WindPlane)?,
            _ => {}
        }
        self.check_reserved()
    }

    fn check_reserved(&self) -> Result<(), String> {
        if self.anchors.iter().any(|(anchor, _)| {
            matches!(anchor, Anchor::ModuleOrigin(board) if self.board != Board::Main || board.origin() != Some(*anchor))
        }) {
            return Err("ModuleOrigin supports Fuel, Trainee, Faults and Wind on Main only".into());
        }
        if self.anchors.iter().any(|(a, _)| {
            matches!(
                a,
                Anchor::LowMarker
                    | Anchor::HighMarker
                    | Anchor::BrakeMarker
                    | Anchor::FuelMarker
                    | Anchor::FocusToken(_)
                    | Anchor::RetryToken(_)
            )
        }) {
            return Err("dynamic or track-opening anchor is reserved".into());
        }
        if self.board == Board::Faults
            && self
                .anchors
                .iter()
                .any(|(a, _)| matches!(a, Anchor::Slot(id) if id.station == StationKind::Fault))
        {
            return Err("fault slots must be defined in fault_slots".into());
        }
        Ok(())
    }

    fn marker(
        &self,
        layout: &mut BoardLayout,
        kind: Track,
        index: usize,
        anchor: Anchor,
    ) -> Option<()> {
        let bounds = self.tracks.iter().find(|(k, _)| *k == kind)?.1.get(index)?;
        layout.put(anchor, rect(*bounds, self.scale));
        if let Some((_, angles)) = self.track_rotations.iter().find(|(k, _)| *k == kind) {
            layout.set_turn(anchor, *angles.get(index)?);
        }
        Some(())
    }

    fn supply(
        &self,
        layout: &mut BoardLayout,
        kind: Supply,
        count: u8,
        at: fn(usize) -> Anchor,
    ) -> Option<()> {
        let region = &self.supplies.iter().find(|(k, _)| *k == kind)?.1;
        let count = usize::from(count);
        if !region.positions.is_empty() && count <= region.positions.len() {
            for (n, bounds) in region.positions.iter().take(count).enumerate() {
                layout.put(at(n), rect(*bounds, self.scale));
            }
            return Some(());
        }
        let columns = count.clamp(1, region.columns);
        let rows = count.div_ceil(columns).max(1);
        let (x, y, w, h) = region.area;
        let units = |value| u16::try_from(value).ok().map(f32::from);
        let size = region.size.min(w / units(columns)?).min(h / units(rows)?);
        for n in 0..count {
            layout.put(
                at(n),
                rect(
                    (
                        x + units(n % columns)? * size,
                        y + units(n / columns)? * size,
                        size * region.fill,
                        size * region.fill,
                    ),
                    self.scale,
                ),
            );
        }
        Some(())
    }

    pub(super) fn for_view(&self, view: &CockpitView) -> Option<BoardLayout> {
        let mut layout = self.layout();
        let station = match self.board {
            Board::Main => {
                self.marker(
                    &mut layout,
                    Track::LowDrag,
                    usize::from(view.low.clamp(2, 12) - 2),
                    Anchor::LowMarker,
                )?;
                self.marker(
                    &mut layout,
                    Track::HighDrag,
                    usize::from(view.high.clamp(2, 12) - 2),
                    Anchor::HighMarker,
                )?;
                self.marker(
                    &mut layout,
                    Track::Brakes,
                    usize::from(view.brake_rating.min(6)),
                    Anchor::BrakeMarker,
                )?;
                self.supply(
                    &mut layout,
                    Supply::Focus,
                    view.focus_tokens,
                    Anchor::FocusToken,
                )?;
                self.supply(&mut layout, Supply::Retry, view.retry, Anchor::RetryToken)?;
                None
            }
            Board::Fuel => {
                let fuel = view.modules.fuel.as_ref()?;
                if view.tuning.fuel > 20 {
                    return None;
                }
                let index = usize::try_from(20 - fuel.level.clamp(-1, 20)).ok()?;
                self.marker(&mut layout, Track::Fuel, index, Anchor::FuelMarker)?;
                Some(StationKind::Fuel)
            }
            Board::Trainee => {
                let trainee = view.modules.trainee.as_ref()?;
                if trainee.taken_left + trainee.row.len() > 6 {
                    return None;
                }
                Some(StationKind::Training)
            }
            Board::Icy => {
                let icy = view.modules.icy.as_ref()?;
                if icy.rungs != [2, 3, 4, 5] || icy.final_rating != 6 {
                    return None;
                }
                self.marker(
                    &mut layout,
                    Track::Icy,
                    icy.completed.min(4),
                    Anchor::BrakeMarker,
                )?;
                Some(StationKind::IcyRung)
            }
            Board::Faults => {
                let faults = view.modules.faults.as_ref()?;
                if faults.active.len() + faults.hidden.len() > self.fault_slots.len() {
                    return None;
                }
                for (n, fault) in faults.active.iter().enumerate() {
                    layout.put(
                        Anchor::Slot(SlotId::new(StationKind::Fault, fault.slot().index)),
                        rect(*self.fault_slots.get(n)?, self.scale),
                    );
                }
                Some(StationKind::Fault)
            }
            Board::Wind => {
                let wind = view.modules.wind.as_ref()?;
                let expected: Vec<_> = glide_path_rules::Tuning::default()
                    .wind_values
                    .into_iter()
                    .map(|v| if wind.reverse { -v } else { v })
                    .collect();
                if wind.values != expected {
                    return None;
                }
                None
            }
            _ => return None,
        };
        self.check_view_slots(&layout, view, station)?;
        Some(layout)
    }

    fn check_view_slots(
        &self,
        layout: &BoardLayout,
        view: &CockpitView,
        station: Option<StationKind>,
    ) -> Option<()> {
        for slot in &view.panel.slots {
            if station.map_or_else(
                || self.board == Board::Main && main_station(slot.id.station),
                |s| slot.id.station == s,
            ) {
                if self.board == Board::Faults
                    && !view.modules.faults.as_ref().is_some_and(|faults| {
                        faults.active.iter().any(|fault| fault.slot() == slot.id)
                    })
                {
                    continue;
                }
                layout.get(Anchor::Slot(slot.id))?;
                if self.board == Board::Main
                    && matches!(
                        slot.id.station,
                        StationKind::Gear | StationKind::Flaps | StationKind::Brakes
                    )
                {
                    layout.get(Anchor::SlotLight(slot.id))?;
                    layout.get(Anchor::SlotSwitch(slot.id, false))?;
                    layout.get(Anchor::SlotSwitch(slot.id, true))?;
                }
            }
        }
        Some(())
    }
}
