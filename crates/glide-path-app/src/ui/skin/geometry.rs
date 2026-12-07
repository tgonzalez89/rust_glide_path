//! Reference-canvas geometry for the illustrated control and module boards.

use glide_path_rules::{CockpitView, ModuleTag, Panel, SlotId, StationKind};
use serde::{Deserialize, Serialize};

use crate::ui::art::{Anchor, Board};
use crate::ui::layout::{BoardLayout, Rect, main_station};

type BoxDef = (f32, f32, f32, f32);

fn point(bounds: BoxDef) -> (f32, f32) {
    (bounds.0 + bounds.2 / 2.0, bounds.1 + bounds.3 / 2.0)
}

fn point_box((x, y): (f32, f32)) -> BoxDef {
    (x - 0.5, y - 0.5, 1.0, 1.0)
}

pub(super) fn anchor_is_area(anchor: Anchor) -> bool {
    matches!(
        anchor,
        Anchor::ApproachWindow
            | Anchor::DescentWindow
            | Anchor::SlotLight(_)
            | Anchor::ApproachArtwork
            | Anchor::AltitudeArtwork
            | Anchor::ScenarioArtwork
            | Anchor::ScenarioHeader
            | Anchor::Segment(_)
            | Anchor::SegmentTraffic(_)
            | Anchor::SegmentDice(_)
            | Anchor::SegmentHeading(_)
            | Anchor::SegmentEvent(_, _)
            | Anchor::Step(_)
            | Anchor::StepFirst(_)
            | Anchor::StepWeather(_, _)
            | Anchor::Station(_)
            | Anchor::TiltDial
            | Anchor::TiltNeedle
            | Anchor::SpeedCell(_)
            | Anchor::Note(_)
            | Anchor::Module(_)
            | Anchor::ModuleReadout(_)
            | Anchor::Badge(_)
            | Anchor::CardTitle(_)
            | Anchor::CardDescription(_)
    )
}

mod points {
    use super::{BoxDef, point, point_box};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub(super) fn serialize<S: Serializer>(
        values: &[BoxDef],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        values
            .iter()
            .copied()
            .map(point)
            .collect::<Vec<_>>()
            .serialize(serializer)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<BoxDef>, D::Error> {
        Ok(Vec::<(f32, f32)>::deserialize(deserializer)?
            .into_iter()
            .map(point_box)
            .collect())
    }
}

mod track_points {
    use super::{BoxDef, Track, point, point_box};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub(super) fn serialize<S: Serializer>(
        values: &[(Track, Vec<BoxDef>)],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        values
            .iter()
            .map(|(kind, boxes)| (*kind, boxes.iter().copied().map(point).collect::<Vec<_>>()))
            .collect::<Vec<_>>()
            .serialize(serializer)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<(Track, Vec<BoxDef>)>, D::Error> {
        Ok(Vec::<(Track, Vec<(f32, f32)>)>::deserialize(deserializer)?
            .into_iter()
            .map(|(kind, values)| (kind, values.into_iter().map(point_box).collect()))
            .collect())
    }
}

mod anchors {
    use super::{Anchor, BoxDef, anchor_is_area, point, point_box};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Serialize, Deserialize)]
    enum Geometry {
        Point((f32, f32)),
        Area(BoxDef),
        Origin((f32, f32)),
    }

    fn is_origin(anchor: Anchor) -> bool {
        matches!(anchor, Anchor::IcyOrigin | Anchor::ModuleOrigin(_))
    }

    pub(super) fn serialize<S: Serializer>(
        values: &[(Anchor, BoxDef)],
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        values
            .iter()
            .map(|(anchor, bounds)| {
                (
                    *anchor,
                    if anchor_is_area(*anchor) {
                        Geometry::Area(*bounds)
                    } else if is_origin(*anchor) {
                        Geometry::Origin((bounds.0, bounds.1))
                    } else {
                        Geometry::Point(point(*bounds))
                    },
                )
            })
            .collect::<Vec<_>>()
            .serialize(serializer)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Vec<(Anchor, BoxDef)>, D::Error> {
        use serde::de::Error;
        Vec::<(Anchor, Geometry)>::deserialize(deserializer)?
            .into_iter()
            .map(|(anchor, geometry)| {
                let bounds = match geometry {
                    Geometry::Area(bounds) if anchor_is_area(anchor) => bounds,
                    Geometry::Origin((x, y)) if is_origin(anchor) => (x, y, 1.0, 1.0),
                    Geometry::Point(p) if !anchor_is_area(anchor) && !is_origin(anchor) => {
                        point_box(p)
                    }
                    _ => return Err(D::Error::custom("anchor geometry does not match its kind")),
                };
                Ok((anchor, bounds))
            })
            .collect()
    }
}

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub(super) enum PointId {
    Anchor(Anchor),
    Supply(Supply, usize),
    FaultSlot(usize),
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Region {
    pub(super) area: BoxDef,
    size: f32,
    columns: usize,
    fill: f32,
    #[serde(default, with = "points")]
    pub(super) positions: Vec<BoxDef>,
}

impl Region {
    fn fallback_position(&self, index: usize, columns: usize) -> Option<BoxDef> {
        let units = |value| u16::try_from(value).ok().map(f32::from);
        Some((
            self.area.0 + units(index % columns)? * self.size,
            self.area.1 + units(index / columns)? * self.size,
            self.size * self.fill,
            self.size * self.fill,
        ))
    }

    #[cfg(feature = "bevy")]
    pub(super) fn initialize_positions(&mut self) -> Result<(), String> {
        if self.positions.is_empty() {
            for index in 0..3 {
                let bounds = self
                    .fallback_position(index, self.columns.min(3))
                    .ok_or("cannot initialize supply token positions")?;
                self.positions.push(point_box(point(bounds)));
            }
        }
        Ok(())
    }
}

/// Coordinates use the reference canvas, regardless of the image's pixel dimensions.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PlateDef {
    pub(crate) board: Board,
    pub(crate) width: f32,
    pub(crate) height: f32,
    /// Degrees per tilt position, authored only on the main board.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) axis_step: Option<f32>,
    #[serde(with = "anchors")]
    pub(crate) anchors: Vec<(Anchor, BoxDef)>,
    #[serde(default, with = "track_points")]
    pub(super) tracks: Vec<(Track, Vec<BoxDef>)>,
    #[serde(default)]
    pub(super) track_rotations: Vec<(Track, Vec<f32>)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) rotations: Vec<(PointId, f32)>,
    #[serde(default)]
    pub(super) supplies: Vec<(Supply, Region)>,
    #[serde(default, with = "points")]
    pub(super) fault_slots: Vec<BoxDef>,
    /// Pivot coordinates are fractions of the resolved component size.
    #[serde(default)]
    pub(super) pivots: Vec<(Anchor, (f32, f32))>,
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
            .map(|(a, r)| (*a, rect(*r, 1.0)))
            .collect();
        let mut layout = BoardLayout::plate(self.board, self.width, self.height, &anchors);
        layout.axis_step = self
            .axis_step
            .unwrap_or(crate::ui::layout::DEFAULT_AXIS_STEP);
        for (anchor, (x, y)) in &self.pivots {
            if let Some(bounds) = layout.get(*anchor) {
                layout.set_pivot(*anchor, (x * bounds.w, y * bounds.h));
            }
        }
        for (id, angle) in &self.rotations {
            if let PointId::Anchor(anchor) = id {
                layout.set_turn(*anchor, *angle);
            }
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
        if ![self.width, self.height]
            .iter()
            .all(|v| v.is_finite() && *v > 0.0)
        {
            return Err("dimensions must be finite and positive".into());
        }
        for (i, (anchor, bounds)) in self.anchors.iter().enumerate() {
            if self.anchors.iter().skip(i + 1).any(|(a, _)| a == anchor) {
                return Err(format!("{anchor:?} is listed twice"));
            }
            if *anchor == Anchor::Board || !valid_rect(*bounds, 1.0) {
                return Err(format!("{anchor:?} has invalid geometry or is reserved"));
            }
        }
        for (i, (kind, boxes)) in self.tracks.iter().enumerate() {
            if self.tracks.iter().skip(i + 1).any(|(k, _)| k == kind) {
                return Err(format!("{kind:?} track is listed twice"));
            }
            if boxes.iter().any(|b| !valid_rect(*b, 1.0)) {
                return Err(format!("{kind:?} track has invalid rectangle geometry"));
            }
        }
        self.check_rotations()?;
        for (i, (kind, region)) in self.supplies.iter().enumerate() {
            if self.supplies.iter().skip(i + 1).any(|(k, _)| k == kind) {
                return Err(format!("{kind:?} supply is listed twice"));
            }
            if !valid_rect(region.area, 1.0)
                || !region.size.is_finite()
                || region.size <= 0.0
                || region.columns == 0
                || region.columns > 255
                || !region.fill.is_finite()
                || !(0.0 < region.fill && region.fill <= 1.0)
                || region
                    .positions
                    .iter()
                    .any(|bounds| !valid_rect(*bounds, 1.0))
            {
                return Err(format!("{kind:?} supply has invalid geometry"));
            }
        }
        if self.fault_slots.iter().any(|b| !valid_rect(*b, 1.0)) {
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
            ) || !bounds.is_some_and(|_| x.is_finite() && y.is_finite())
            {
                return Err(format!("{anchor:?} pivot is invalid"));
            }
        }
        self.check_required()
    }

    fn check_rotations(&self) -> Result<(), String> {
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
        for (i, (id, angle)) in self.rotations.iter().enumerate() {
            if !angle.is_finite()
                || self
                    .rotations
                    .iter()
                    .skip(i + 1)
                    .any(|(other, _)| other == id)
            {
                return Err("placement rotations must be unique and finite".into());
            }
            let exists = match id {
                PointId::Anchor(anchor) => {
                    self.anchors.iter().any(|(a, _)| a == anchor)
                        && !anchor_is_area(*anchor)
                        && !matches!(
                            anchor,
                            Anchor::Axis
                                | Anchor::WindPlane
                                | Anchor::IcyOrigin
                                | Anchor::ModuleOrigin(_)
                        )
                }
                PointId::Supply(kind, index) => self
                    .supplies
                    .iter()
                    .any(|(k, region)| k == kind && *index < region.positions.len()),
                PointId::FaultSlot(index) => *index < self.fault_slots.len(),
            };
            if !exists {
                return Err("rotation references an invalid placement".into());
            }
        }
        Ok(())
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
        layout.put(anchor, rect(*bounds, 1.0));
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
                layout.put(at(n), rect(*bounds, 1.0));
                if let Some((_, angle)) = self
                    .rotations
                    .iter()
                    .find(|(id, _)| *id == PointId::Supply(kind, n))
                {
                    layout.set_turn(at(n), *angle);
                }
            }
            return Some(());
        }
        let columns = count.clamp(1, region.columns);
        for n in 0..count {
            layout.put(at(n), rect(region.fallback_position(n, columns)?, 1.0));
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
                    let anchor = Anchor::Slot(SlotId::new(StationKind::Fault, fault.slot().index));
                    layout.put(anchor, rect(*self.fault_slots.get(n)?, 1.0));
                    if let Some((_, angle)) = self
                        .rotations
                        .iter()
                        .find(|(id, _)| *id == PointId::FaultSlot(n))
                    {
                        layout.set_turn(anchor, *angle);
                    }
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
