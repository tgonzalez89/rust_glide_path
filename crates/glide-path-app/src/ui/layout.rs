//! Where things go on each board: anchors (named rectangles) in board pixels.
//!
//! The [`Layout`] trait is the seam between the code-drawn boards and hand-drawn ones: the
//! drawing and the click handling only ever ask a [`BoardLayout`] where an anchor is.
//! [`CodeLayout`] computes the anchors from the data (N segments give N tiles, the panel's
//! stations wrap in rows); `SkinLayout` (`ui/skin.rs`) takes the anchors of hand-drawn plates
//! instead where they cover the board.

#[cfg(test)]
use glide_path_rules::SlotId;
use glide_path_rules::{AbilityId, CockpitView, Descent, ModuleTag, Panel, Route, StationKind};
use serde::{Deserialize, Serialize};

use super::art::Note;

use super::art::{Anchor, ArtKey, Board};

pub(crate) const DEFAULT_AXIS_STEP: f32 = 25.0;

/// Shared title geometry in the card reference canvas.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CardTitleLayout {
    pub(crate) text: (f32, f32, f32, f32),
    pub(crate) font: f32,
}

impl Default for CardTitleLayout {
    fn default() -> Self {
        Self {
            text: (88.0, 11.0, 288.0, 52.0),
            font: 28.0,
        }
    }
}

impl CardTitleLayout {
    pub(crate) fn check(self) -> Result<(), String> {
        let (x, y, w, h) = self.text;
        if [x, y, w, h, self.font].iter().any(|v| !v.is_finite())
            || x < 0.0
            || y < 0.0
            || w <= 0.0
            || h <= 0.0
            || x + w > CARD_DISPLAY_WIDTH
            || y + h > CARD_DISPLAY_HEIGHT
            || self.font <= 0.0
        {
            return Err("card title box must fit the reference card and font size must be positive and finite".into());
        }
        Ok(())
    }
}

/// Card geometry in the 464 by 306 reference canvas.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CardLayout {
    pub(crate) text: (f32, f32, f32, f32),
    pub(crate) font: f32,
    pub(crate) captain: (f32, f32),
    pub(crate) first_officer: (f32, f32),
}

impl Default for CardLayout {
    fn default() -> Self {
        Self {
            text: (22.0, 78.0, 419.0, 120.0),
            font: 25.0,
            captain: (79.0, 236.0),
            first_officer: (385.0, 236.0),
        }
    }
}

impl CardLayout {
    pub(crate) fn for_ability(ability: AbilityId) -> Self {
        let mut layout = Self::default();
        match ability {
            AbilityId::Synchronisation => {
                layout.text.3 = 154.0;
                layout.font = 18.0;
            }
            AbilityId::WorkingTogether => {
                layout.text.3 = 112.0;
                layout.font = 15.0;
                layout.captain = (80.0, 235.0);
                layout.first_officer = (385.0, 235.0);
            }
            AbilityId::Adaptation
            | AbilityId::Anticipation
            | AbilityId::Control
            | AbilityId::Mastery => {}
        }
        layout
    }

    pub(crate) fn check(self) -> Result<(), String> {
        let (x, y, w, h) = self.text;
        let values = [
            x,
            y,
            w,
            h,
            self.font,
            self.captain.0,
            self.captain.1,
            self.first_officer.0,
            self.first_officer.1,
        ];
        if values.iter().any(|value| !value.is_finite())
            || x < 0.0
            || y < 0.0
            || w <= 0.0
            || h <= 0.0
            || x + w > CARD_DISPLAY_WIDTH
            || y + h > CARD_DISPLAY_HEIGHT
            || self.font <= 0.0
            || [self.captain, self.first_officer].iter().any(|(x, y)| {
                *x < 0.0 || *x > CARD_DISPLAY_WIDTH || *y < 0.0 || *y > CARD_DISPLAY_HEIGHT
            })
        {
            return Err("card text box and die centres must fit the reference card; font size must be positive and finite".into());
        }
        Ok(())
    }
}
pub(crate) fn wind_step() -> f32 {
    360.0 / units(glide_path_rules::Tuning::default().wind_values.len())
}

/// Align the current track space's centre with the board opening's centre.
pub(crate) fn track_offset(window: Rect, space: Rect) -> (f32, f32) {
    (
        window.x + (window.w - space.w) / 2.0 - space.x,
        window.y + (window.h - space.h) / 2.0 - space.y,
    )
}

/// Fixed cell centres within a capacity bucket; physical pieces are never shrunk.
pub(crate) fn traffic_grid(region: Rect, tokens: u8, size: (f32, f32)) -> Vec<Rect> {
    let capacity = usize::from(tokens).div_ceil(4) * 4;
    if capacity == 0 {
        return Vec::new();
    }
    let (columns, rows) = (1..=capacity)
        .filter(|columns| capacity.is_multiple_of(*columns))
        .map(|columns| (columns, capacity / columns))
        .max_by(|(ac, ar), (bc, br)| {
            let fit = |columns, rows| {
                (region.w / units(columns) / size.0).min(region.h / units(rows) / size.1)
            };
            fit(*ac, *ar).total_cmp(&fit(*bc, *br))
        })
        .unwrap_or((1, capacity));
    let (cw, ch) = (region.w / units(columns), region.h / units(rows));
    (0..usize::from(tokens))
        .map(|index| {
            Rect::new(
                region.x + (units(index % columns) + 0.5) * cw - size.0 / 2.0,
                region.y + (units(index / columns) + 0.5) * ch - size.1 / 2.0,
                size.0,
                size.1,
            )
        })
        .collect()
}

pub(crate) fn place_traffic(layout: &mut BoardLayout, route: &Route, size: (f32, f32)) {
    for (index, segment) in route.segments.iter().enumerate() {
        if let Some(region) = layout.get(Anchor::SegmentTraffic(index)) {
            for (token, bounds) in traffic_grid(region, segment.traffic, size)
                .into_iter()
                .enumerate()
            {
                layout.replace(Anchor::SegmentTrafficPiece(index, token), bounds);
            }
        }
    }
}

/// A rectangle in board pixels, from the board's top-left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Rect {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) w: f32,
    pub(crate) h: f32,
}

impl Rect {
    pub(crate) const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub(crate) fn scaled(self, scale: f32) -> Self {
        let w = self.w * scale;
        let h = self.h * scale;
        Self::new(
            self.x + (self.w - w) / 2.0,
            self.y + (self.h - h) / 2.0,
            w,
            h,
        )
    }

    /// Whether `self` lies within `outer`.
    #[cfg(test)]
    pub(crate) fn inside(&self, outer: &Self) -> bool {
        self.x >= outer.x
            && self.y >= outer.y
            && self.x + self.w <= outer.x + outer.w
            && self.y + self.h <= outer.y + outer.h
    }

    /// Whether `self` and `other` share any area.
    #[cfg(test)]
    pub(crate) fn overlaps(&self, other: &Self) -> bool {
        self.x < other.x + other.w
            && other.x < self.x + self.w
            && self.y < other.y + other.h
            && other.y < self.y + self.h
    }

    pub(crate) fn union(self, other: Self) -> Self {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Self::new(
            x,
            y,
            (self.x + self.w).max(other.x + other.w) - x,
            (self.y + self.h).max(other.y + other.h) - y,
        )
    }

    pub(crate) fn turned(self, degrees: f32) -> Self {
        let (px, py) = (self.w / 2.0, self.h / 2.0);
        let (sin, cos) = degrees.to_radians().sin_cos();
        let points = [(0.0, 0.0), (self.w, 0.0), (0.0, self.h), (self.w, self.h)].map(|(x, y)| {
            (
                self.x + px + (x - px) * cos - (y - py) * sin,
                self.y + py + (x - px) * sin + (y - py) * cos,
            )
        });
        let x = points.iter().map(|p| p.0).fold(f32::INFINITY, f32::min);
        let y = points.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
        let right = points.iter().map(|p| p.0).fold(f32::NEG_INFINITY, f32::max);
        let bottom = points.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max);
        Self::new(x, y, right - x, bottom - y)
    }
}

/// A board's size and its anchors.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BoardLayout {
    pub(crate) board: Board,
    pub(crate) artwork: Option<ArtKey>,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) axis_step: f32,
    anchors: Vec<(Anchor, Rect)>,
    turns: Vec<(Anchor, f32)>,
}

impl BoardLayout {
    fn new(board: Board, width: f32, height: f32) -> Self {
        Self {
            board,
            artwork: None,
            width,
            height,
            axis_step: DEFAULT_AXIS_STEP,
            anchors: vec![(Anchor::Board, Rect::new(0.0, 0.0, width, height))],
            turns: Vec::new(),
        }
    }

    pub(crate) fn put(&mut self, anchor: Anchor, rect: Rect) {
        self.anchors.push((anchor, rect));
    }

    pub(crate) fn replace(&mut self, anchor: Anchor, rect: Rect) {
        if let Some((_, existing)) = self.anchors.iter_mut().find(|(a, _)| *a == anchor) {
            *existing = rect;
        } else {
            self.put(anchor, rect);
        }
    }

    #[cfg(feature = "bevy")]
    pub(crate) fn retain_anchors(&mut self, keep: impl Fn(Anchor) -> bool) {
        self.anchors.retain(|(anchor, _)| keep(*anchor));
    }

    pub(crate) fn scale(&mut self, sx: f32, sy: f32) {
        self.width *= sx;
        self.height *= sy;
        for (_, rect) in &mut self.anchors {
            rect.x *= sx;
            rect.y *= sy;
            rect.w *= sx;
            rect.h *= sy;
        }
    }

    pub(crate) fn shift_content_down(&mut self, dy: f32) {
        self.height += dy;
        for (anchor, rect) in &mut self.anchors {
            if *anchor == Anchor::Board {
                rect.h = self.height;
            } else {
                rect.y += dy;
            }
        }
    }

    pub(crate) fn set_turn(&mut self, anchor: Anchor, degrees: f32) {
        self.turns.push((anchor, degrees));
    }

    pub(crate) fn turn(&self, anchor: Anchor) -> f32 {
        self.turns
            .iter()
            .find(|(a, _)| *a == anchor)
            .map_or(0.0, |(_, turn)| *turn)
    }

    /// Where `anchor` is, if this board has it.
    pub(crate) fn get(&self, anchor: Anchor) -> Option<Rect> {
        self.anchors
            .iter()
            .find(|(a, _)| *a == anchor)
            .map(|(_, rect)| *rect)
    }

    /// Every anchor, the whole board first.
    pub(crate) fn anchors(&self) -> &[(Anchor, Rect)] {
        &self.anchors
    }

    /// A board laid out on a hand-drawn plate of `width` by `height`.
    pub(crate) fn plate(board: Board, width: f32, height: f32, anchors: &[(Anchor, Rect)]) -> Self {
        let mut layout = Self::new(board, width, height);
        for (anchor, rect) in anchors {
            layout.put(*anchor, *rect);
        }
        layout
    }
}

/// Gives the anchors of each board.
pub(crate) trait Layout {
    fn ability_title(&self) -> CardTitleLayout {
        CardTitleLayout::default()
    }
    fn ability_card(&self, ability: AbilityId) -> CardLayout {
        CardLayout::for_ability(ability)
    }
    fn component_rect(&self, _art: ArtKey, rect: Rect) -> Rect {
        rect
    }
    /// Optional combined main board, using the supplied view's live marker positions.
    fn main(&self, _view: &CockpitView) -> Option<BoardLayout> {
        None
    }
    /// Optional illustrated module board.
    fn module_board(&self, _board: Board, _view: &CockpitView) -> Option<BoardLayout> {
        None
    }
    /// The main board's track openings.
    fn track_frame(&self) -> BoardLayout;
    /// The route track for `route`'s segments.
    fn route(&self, route: &Route) -> BoardLayout;
    fn route_for(&self, route: &Route, _scenario: &str) -> BoardLayout {
        self.route(route)
    }
    /// Artwork for a route or scenario, when supplied by the skin.
    fn approach_art(&self, _id: &str) -> Option<ArtKey> {
        None
    }
    fn approach_for(&self, route: &Route) -> Option<ArtKey> {
        self.approach_art(&route.id)
    }
    fn scenario_art(&self, _id: &str) -> Option<ArtKey> {
        None
    }
    fn altitude_art(&self, _descent: &Descent) -> Option<ArtKey> {
        None
    }
    /// A compact overview of the whole route.
    fn route_overview(&self, route: &Route) -> BoardLayout;
    /// The descent track for `descent`'s steps.
    fn descent(&self, descent: &Descent) -> BoardLayout;
    /// The panel with `panel`'s stations and slots.
    fn panel(&self, panel: &Panel) -> BoardLayout;
    /// A hand of `dice` dice.
    fn hand(&self, dice: usize) -> BoardLayout;
    /// The instruments, with `focus` focus token spots and `retry` retry token spots.
    fn instruments(&self, focus: usize, retry: usize) -> BoardLayout;
    /// The modules board, with these rows top to bottom.
    fn modules(&self, rows: &[Row]) -> BoardLayout;
}

/// A row of the modules board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Row {
    /// A module widget: a titled plate, a readout beside the title, and `cells` cells.
    Widget { tag: ModuleTag, cells: usize },
    /// `count` badges, wrapping.
    Badges(usize),
    /// `count` ability cards, wrapping.
    Cards(usize),
}

/// The order stations appear on the panel.
pub(crate) const STATIONS: [StationKind; 11] = [
    StationKind::Attitude,
    StationKind::Thrust,
    StationKind::Comms,
    StationKind::Gear,
    StationKind::Flaps,
    StationKind::Brakes,
    StationKind::IcyRung,
    StationKind::Focus,
    StationKind::Fuel,
    StationKind::Training,
    StationKind::Fault,
];

/// Space around a board's content.
const PAD: f32 = 8.0;
/// Space between tiles or blocks.
const GAP: f32 = 4.0;
/// A route or descent tile.
const TILE_W: f32 = 124.0;
const TILE_H: f32 = 72.0;
const HEADER_H: f32 = 48.0;
const ART_HEADER_H: f32 = TILE_W * 35.0 / 173.0;
const ART_TOP_H: f32 = (TILE_H + GAP) * 5.0 / 96.0;
const ART_FOOTER_H: f32 = (TILE_H + GAP) * 10.0 / 96.0;
/// The top of the main board, scaled from the source image.
pub(crate) const TRACK_FRAME_WIDTH: f32 = 485.6;
pub(crate) const TRACK_FRAME_HEIGHT: f32 = 80.0;
#[cfg(test)]
pub(crate) const MAIN_HEIGHT: f32 = 680.0;
pub(crate) const TRACK_ROUTE_X: f32 = 90.0;
pub(crate) const TRACK_DESCENT_X: f32 = 273.2;
const TRACK_WINDOW_Y: f32 = 4.0;

/// The board origin that aligns its tiles with an opening.
#[cfg(test)]
pub(crate) const fn track_left(window_x: f32) -> f32 {
    window_x - PAD
}
/// A slot or a die.
const SLOT: f32 = 46.0;
const SLOT_GAP: f32 = 6.0;
/// A slot's light, under it.
const LIGHT_H: f32 = 8.0;
/// A station's title, above its slots.
const TITLE_H: f32 = 22.0;
/// The panel's widest row.
const PANEL_W: f32 = 420.0;
/// The lowest and highest speed two dice make.
pub(crate) const SPEEDS: std::ops::RangeInclusive<u8> = 2..=12;
/// The instruments board.
const INSTRUMENTS_W: f32 = 424.0;
const DIAL: f32 = 112.0;
const CELL: f32 = 24.0;
const TOKEN: f32 = 26.0;
/// The modules board (it sits in the side column).
pub(crate) const MODULES_W: f32 = 464.0;
const WIDGET_H: f32 = 58.0;
const MODULE_CELL_H: f32 = 26.0;
const BADGE_H: f32 = 26.0;
const BADGES_PER_ROW: usize = 4;
pub(crate) const CARD_DISPLAY_WIDTH: f32 = 464.0;
pub(crate) const CARD_DISPLAY_HEIGHT: f32 = 306.0;

/// The widest a module's cells get.
const fn cell_width(tag: ModuleTag) -> f32 {
    match tag {
        ModuleTag::SystemFaults => 84.0,
        ModuleTag::Fuel | ModuleTag::FuelLeak => 22.0,
        _ => 40.0,
    }
}

/// `count` boxes of `height` in rows of `per_row` across the board's width, from `top`;
/// returns their rectangles and the height used.
fn grid(count: usize, per_row: usize, height: f32, top: f32) -> (Vec<Rect>, f32) {
    let width = (MODULES_W - 2.0 * PAD - units(per_row - 1) * GAP) / units(per_row);
    let rects = (0..count)
        .map(|n| {
            let (row, column) = (n / per_row, n % per_row);
            Rect::new(
                units(column).mul_add(width + GAP, PAD),
                units(row).mul_add(height + GAP, top),
                width,
                height,
            )
        })
        .collect();
    let rows = count.div_ceil(per_row);
    (rects, units(rows).mul_add(height + GAP, -GAP).max(0.0))
}

fn card_grid(count: usize, (width, height): (f32, f32), top: f32) -> (Vec<Rect>, f32) {
    let columns = (1..=count)
        .take_while(|n| units(*n).mul_add(width + GAP, -GAP) <= MODULES_W - 2.0 * PAD)
        .last()
        .unwrap_or(1);
    let rects = (0..count)
        .map(|n| {
            Rect::new(
                units(n % columns).mul_add(width + GAP, PAD),
                units(n / columns).mul_add(height + GAP, top),
                width,
                height,
            )
        })
        .collect();
    (
        rects,
        units(count.div_ceil(columns))
            .mul_add(height + GAP, -GAP)
            .max(0.0),
    )
}

/// Anchors computed from the data, for the code-drawn boards.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct CodeLayout;

/// Whether a station belongs on the common control panel rather than a module.
pub(crate) const fn main_station(station: StationKind) -> bool {
    matches!(
        station,
        StationKind::Attitude
            | StationKind::Thrust
            | StationKind::Comms
            | StationKind::Gear
            | StationKind::Flaps
            | StationKind::Brakes
            | StationKind::Focus
    )
}

/// The main-board artwork is scaled uniformly from its 607 by 850 source.
#[cfg(test)]
fn main_rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x * 0.8, y * 0.8, w * 0.8, h * 0.8)
}

#[cfg(test)]
fn main_tokens(
    layout: &mut BoardLayout,
    count: u8,
    area: Rect,
    size: f32,
    at: fn(usize) -> Anchor,
) {
    let count = usize::from(count);
    let columns = count.clamp(1, 6);
    let rows = count.div_ceil(columns).max(1);
    let size = size.min(area.w / units(columns)).min(area.h / units(rows));
    for n in 0..count {
        layout.put(
            at(n),
            main_rect(
                units(n % columns).mul_add(size, area.x),
                units(n / columns).mul_add(size, area.y),
                size * 0.9,
                size * 0.9,
            ),
        );
    }
}

#[cfg(test)]
impl CodeLayout {
    pub(crate) fn module_board(board: Board, view: &CockpitView) -> Option<BoardLayout> {
        use StationKind::{Fault, Fuel, IcyRung, Training};
        let mut anchors = Vec::new();
        let rect = |x, y, w, h| main_rect(x, y, w, h);
        let (width, height) = match board {
            Board::Fuel => {
                let fuel = view.modules.fuel.as_ref()?;
                if view.tuning.fuel > 20 {
                    return None;
                }
                anchors.push((
                    Anchor::Slot(SlotId::new(Fuel, 0)),
                    rect(31.0, 27.0, 56.0, 56.0),
                ));
                let level = f32::from(fuel.level.clamp(-1, 20));
                anchors.push((
                    Anchor::FuelMarker,
                    rect(75.0, 108.0 + (20.0 - level) * 21.8, 29.0, 40.0),
                ));
                (118.0, 637.0)
            }
            Board::Trainee => {
                view.modules.trainee.as_ref()?;
                for (n, x) in [18.0, 564.0].into_iter().enumerate() {
                    anchors.push((
                        Anchor::Slot(SlotId::new(Training, u8::try_from(n).ok()?)),
                        rect(x, 17.0, 60.0, 60.0),
                    ));
                }
                for n in 0..6 {
                    anchors.push((
                        Anchor::ModuleCell(ModuleTag::Trainee, n),
                        rect(107.0 + units(n) * 77.0, 27.0, 40.0, 40.0),
                    ));
                }
                (641.0, 95.0)
            }
            Board::Icy => {
                let icy = view.modules.icy.as_ref()?;
                if icy.rungs != [2, 3, 4, 5] || icy.final_rating != 6 {
                    return None;
                }
                for n in 0..4 {
                    for half in 0..2 {
                        let index = u8::try_from(2 * n + half).ok()?;
                        anchors.push((
                            Anchor::Slot(SlotId::new(IcyRung, index)),
                            rect(
                                28.0 + units(n) * 95.0,
                                if half == 0 { 17.0 } else { 151.0 },
                                60.0,
                                60.0,
                            ),
                        ));
                    }
                }
                let x = [30.0, 107.0, 202.0, 297.0, 375.0]
                    .get(icy.completed.min(4))
                    .copied()?;
                anchors.push((Anchor::BrakeMarker, rect(x - 9.0, 106.0, 18.0, 26.0)));
                (402.0, 233.0)
            }
            Board::Faults => {
                let faults = view.modules.faults.as_ref()?;
                for n in 0..(faults.active.len() + faults.hidden.len()).min(6) {
                    let y = 38.0 + units(n) * 83.0;
                    anchors.push((
                        Anchor::ModuleCell(ModuleTag::SystemFaults, n),
                        rect(8.0, y, 138.0, 73.0),
                    ));
                    if let Some(fault) = faults.active.get(n) {
                        anchors.push((
                            Anchor::Slot(SlotId::new(Fault, fault.slot().index)),
                            rect(80.0, y + 7.0, 58.0, 58.0),
                        ));
                    }
                }
                (155.0, 567.0)
            }
            Board::Wind => {
                let wind = view.modules.wind.as_ref()?;
                let expected = glide_path_rules::Tuning::default().wind_values;
                let expected: Vec<i8> = expected
                    .into_iter()
                    .map(|value| if wind.reverse { -value } else { value })
                    .collect();
                if wind.values != expected {
                    return None;
                }
                anchors.push((Anchor::WindPlane, rect(54.0, 53.0, 170.0, 170.0)));
                (278.0, 276.0)
            }
            _ => return None,
        };
        Some(BoardLayout::plate(
            board,
            width * 0.8,
            height * 0.8,
            &anchors,
        ))
    }

    pub(crate) fn main_board(view: &CockpitView) -> BoardLayout {
        use StationKind::{Attitude, Brakes, Comms, Flaps, Focus, Gear, Thrust};
        let mut layout = BoardLayout::new(Board::Main, TRACK_FRAME_WIDTH, MAIN_HEIGHT);
        layout.put(Anchor::ApproachWindow, main_rect(112.5, 5.0, 155.0, 90.0));
        layout.put(Anchor::DescentWindow, main_rect(341.5, 5.0, 155.0, 90.0));
        let spaces: &[(StationKind, &[(f32, f32)])] = &[
            (Attitude, &[(112.0, 126.0), (428.0, 126.0)]),
            (Thrust, &[(176.0, 430.0), (365.0, 430.0)]),
            (Comms, &[(20.0, 117.0), (527.0, 25.0), (527.0, 117.0)]),
            (Gear, &[(20.0, 310.0), (20.0, 446.0), (20.0, 582.0)]),
            (
                Flaps,
                &[
                    (527.0, 310.0),
                    (527.0, 446.0),
                    (527.0, 582.0),
                    (527.0, 717.0),
                ],
            ),
            (Brakes, &[(183.0, 613.0), (275.0, 613.0), (367.0, 613.0)]),
            (Focus, &[(183.0, 763.0), (275.0, 763.0), (367.0, 763.0)]),
        ];
        for (station, positions) in spaces {
            for (index, (x, y)) in positions.iter().copied().enumerate() {
                let Ok(index) = u8::try_from(index) else {
                    continue;
                };
                let id = SlotId::new(*station, index);
                layout.put(Anchor::Slot(id), main_rect(x, y, 60.0, 60.0));
                if matches!(station, Gear | Flaps | Brakes) {
                    let light_y = y + 75.0;
                    layout.put(Anchor::SlotLight(id), main_rect(x, light_y, 64.0, 36.0));
                    layout.put(
                        Anchor::SlotSwitch(id, false),
                        main_rect(x + 34.0, light_y + 5.0, 26.0, 26.0),
                    );
                    layout.put(
                        Anchor::SlotSwitch(id, true),
                        main_rect(x + 4.0, light_y + 5.0, 26.0, 26.0),
                    );
                }
            }
        }
        layout.put(Anchor::Axis, main_rect(177.0, 120.0, 254.0, 254.0));
        main_markers(&mut layout, view);
        main_tokens(
            &mut layout,
            view.focus_tokens,
            Rect::new(26.0, 726.0, 145.0, 96.0),
            36.0,
            Anchor::FocusToken,
        );
        main_tokens(
            &mut layout,
            view.retry,
            Rect::new(12.0, 18.0, 94.0, 88.0),
            30.0,
            Anchor::RetryToken,
        );
        layout
    }
}

#[cfg(test)]
fn main_markers(layout: &mut BoardLayout, view: &CockpitView) {
    let speed = [
        (133.0, 266.0),
        (144.0, 313.0),
        (174.0, 358.0),
        (211.0, 389.0),
        (256.0, 406.0),
        (305.0, 414.0),
        (352.0, 406.0),
        (399.0, 389.0),
        (433.0, 358.0),
        (462.0, 315.0),
        (474.0, 267.0),
    ];
    let point = |value: u8, high: bool| {
        let index = usize::from(value.clamp(2, 12) - 2);
        let (x, y) = speed.get(index).copied().unwrap_or((133.0, 266.0));
        let neighbour = if high {
            speed.get(index + 1)
        } else {
            index.checked_sub(1).and_then(|n| speed.get(n))
        };
        neighbour.map_or((x, y - 25.0), |(nx, ny)| ((x + nx) / 2.0, (y + ny) / 2.0))
    };
    for (anchor, value, high) in [
        (Anchor::LowMarker, view.low, false),
        (Anchor::HighMarker, view.high, true),
    ] {
        let (x, y) = point(value, high);
        layout.put(anchor, main_rect(x - 9.0, y - 13.0, 18.0, 26.0));
    }
    let brake = [
        (193.0, 539.0),
        (193.0, 539.0),
        (214.0, 553.0),
        (260.0, 572.0),
        (307.0, 579.0),
        (353.0, 572.0),
        (399.0, 553.0),
    ];
    let (x, y) = brake
        .get(usize::from(view.brake_rating.min(6)))
        .copied()
        .unwrap_or((193.0, 539.0));
    layout.put(
        Anchor::BrakeMarker,
        main_rect(x - 9.0, y - 13.0, 18.0, 26.0),
    );
}

/// A count as a number of pixels' multiplier (boards never hold anywhere near `u16::MAX`).
fn units(n: usize) -> f32 {
    f32::from(u16::try_from(n).unwrap_or(u16::MAX))
}

/// The height of a column of `n` tiles, with padding.
fn column_height(n: usize) -> f32 {
    let n = units(n);
    2.0f32.mul_add(PAD, n * TILE_H + (n - 1.0).max(0.0) * GAP)
}

/// The top of tile `row` (0 at the top) in a column.
fn tile_top(row: usize) -> f32 {
    units(row).mul_add(TILE_H + GAP, PAD)
}

/// The left of slot `n` in a row starting at `x`.
fn slot_left(x: f32, n: usize) -> f32 {
    units(n).mul_add(SLOT + SLOT_GAP, x)
}

impl Layout for CodeLayout {
    fn track_frame(&self) -> BoardLayout {
        let mut layout = BoardLayout::new(Board::TrackFrame, TRACK_FRAME_WIDTH, TRACK_FRAME_HEIGHT);
        layout.put(
            Anchor::ApproachWindow,
            Rect::new(TRACK_ROUTE_X, TRACK_WINDOW_Y, TILE_W, TILE_H),
        );
        layout.put(
            Anchor::DescentWindow,
            Rect::new(TRACK_DESCENT_X, TRACK_WINDOW_Y, TILE_W, TILE_H),
        );
        layout
    }

    /// Segments in a column, the runway at the top (the plane flies up).
    fn route(&self, route: &Route) -> BoardLayout {
        let n = route.segments.len();
        let mut layout = BoardLayout::new(
            Board::Route,
            2.0f32.mul_add(PAD, TILE_W),
            column_height(n) + HEADER_H + ART_FOOTER_H,
        );
        layout.put(
            Anchor::ScenarioHeader,
            Rect::new(PAD, PAD, TILE_W, HEADER_H),
        );
        layout.put(
            Anchor::ScenarioArtwork,
            Rect::new(
                PAD,
                PAD + HEADER_H - ART_TOP_H - ART_HEADER_H,
                TILE_W,
                ART_HEADER_H,
            ),
        );
        layout.put(
            Anchor::ApproachArtwork,
            Rect::new(
                PAD,
                PAD + HEADER_H - ART_TOP_H,
                TILE_W,
                units(n).mul_add(TILE_H + GAP, ART_TOP_H + ART_FOOTER_H),
            ),
        );
        for (index, segment) in route.segments.iter().enumerate() {
            let (x, y) = (PAD, HEADER_H + tile_top(n - 1 - index));
            layout.put(Anchor::Segment(index), Rect::new(x, y, TILE_W, TILE_H));
            layout.put(
                Anchor::SegmentTraffic(index),
                Rect::new(x + 4.0, y + 18.0, 48.0, 44.0),
            );
            layout.put(
                Anchor::SegmentDice(index),
                Rect::new(x + 62.0, y + 6.0, 56.0, 18.0),
            );
            layout.put(
                Anchor::SegmentHeading(index),
                Rect::new(x + 62.0, y + 27.0, 56.0, 18.0),
            );
            for k in 0..segment.events.len() {
                let width = 56.0 / units(segment.events.len());
                layout.put(
                    Anchor::SegmentEvent(index, k),
                    Rect::new(units(k).mul_add(width, x + 62.0), y + 48.0, width, 18.0),
                );
            }
        }
        place_traffic(&mut layout, route, (12.0, 12.0));
        layout
    }

    fn route_overview(&self, route: &Route) -> BoardLayout {
        const WIDTH: f32 = 290.0;
        const HEIGHT: f32 = 36.0;
        let n = route.segments.len();
        let mut layout = BoardLayout::new(
            Board::RouteOverview,
            WIDTH + 2.0 * PAD,
            2.0 * PAD + units(n) * (HEIGHT + GAP) - GAP,
        );
        for (index, segment) in route.segments.iter().enumerate() {
            let x = PAD;
            let y = units(n - 1 - index).mul_add(HEIGHT + GAP, PAD);
            layout.put(Anchor::Segment(index), Rect::new(x, y, WIDTH, HEIGHT));
            layout.put(
                Anchor::SegmentTraffic(index),
                Rect::new(x + 36.0, y + 4.0, 72.0, 28.0),
            );
            layout.put(
                Anchor::SegmentDice(index),
                Rect::new(x + 112.0, y + 8.0, 40.0, 20.0),
            );
            layout.put(
                Anchor::SegmentHeading(index),
                Rect::new(x + 155.0, y + 8.0, 55.0, 20.0),
            );
            for k in 0..segment.events.len() {
                let width = 72.0 / units(segment.events.len());
                layout.put(
                    Anchor::SegmentEvent(index, k),
                    Rect::new(units(k).mul_add(width, x + 214.0), y + 8.0, width, 20.0),
                );
            }
        }
        place_traffic(&mut layout, route, (12.0, 12.0));
        layout
    }

    /// Steps in a column, the ground at the top, like the approach track.
    fn descent(&self, descent: &Descent) -> BoardLayout {
        let n = descent.steps.len();
        let mut layout = BoardLayout::new(
            Board::Descent,
            2.0f32.mul_add(PAD, TILE_W),
            column_height(n),
        );
        for (index, step) in descent.steps.iter().enumerate() {
            let (x, y) = (PAD, tile_top(n - 1 - index));
            layout.put(Anchor::Step(index), Rect::new(x, y, TILE_W, TILE_H));
            layout.put(
                Anchor::StepFirst(index),
                Rect::new(x + 6.0, y + TILE_H - 24.0, 40.0, 18.0),
            );
            layout.put(
                Anchor::StepRetry(index),
                Rect::new(x + TILE_W - 30.0, y + 6.0, 24.0, 24.0),
            );
            for k in 0..step.weather.len() {
                let left = units(k).mul_add(40.0, x + 50.0);
                layout.put(
                    Anchor::StepWeather(index, k),
                    Rect::new(left, y + TILE_H - 26.0, 36.0, 20.0),
                );
            }
        }
        layout
    }

    /// Stations in rows, left to right, wrapping when a row is full. A station with more than
    /// six slots (the Icy Runway ladder) puts them in two rows.
    fn panel(&self, panel: &Panel) -> BoardLayout {
        let row_h = SLOT + 3.0 + LIGHT_H + 4.0;
        let mut placed = Vec::new();
        let (mut x, mut y, mut line_h, mut widest) = (PAD, PAD, 0.0f32, 0.0f32);
        for station in STATIONS {
            let slots: Vec<_> = panel.station(station).map(|slot| slot.id).collect();
            if slots.is_empty() {
                continue;
            }
            let per_row = if slots.len() > 6 {
                slots.len().div_ceil(2)
            } else {
                slots.len()
            };
            let rows = slots.len().div_ceil(per_row);
            let block_w = slot_left(2.0 * PAD, per_row) - SLOT_GAP;
            let block_h = units(rows).mul_add(row_h, TITLE_H + PAD - 4.0);
            if x > PAD && x + block_w > PANEL_W {
                x = PAD;
                y += line_h + GAP;
                line_h = 0.0;
            }
            placed.push((station, slots, per_row, Rect::new(x, y, block_w, block_h)));
            widest = widest.max(x + block_w);
            line_h = line_h.max(block_h);
            x += block_w + GAP;
        }
        let height = if placed.is_empty() {
            2.0 * PAD
        } else {
            y + line_h + PAD
        };
        let mut layout = BoardLayout::new(Board::Panel, widest + PAD, height);
        for (station, slots, per_row, block) in placed {
            layout.put(Anchor::Station(station), block);
            for (n, id) in slots.into_iter().enumerate() {
                let left = slot_left(block.x + PAD, n % per_row);
                let top = units(n / per_row).mul_add(row_h, block.y + TITLE_H);
                layout.put(Anchor::Slot(id), Rect::new(left, top, SLOT, SLOT));
                layout.put(
                    Anchor::SlotLight(id),
                    Rect::new(left, top + SLOT + 3.0, SLOT, LIGHT_H),
                );
            }
        }
        layout
    }

    /// Dice in a row.
    fn hand(&self, dice: usize) -> BoardLayout {
        const HAND_GAP: f32 = SLOT_GAP + 6.0;
        let width = units(dice.max(1)).mul_add(SLOT + HAND_GAP, 2.0 * PAD - HAND_GAP);
        let mut layout = BoardLayout::new(Board::Hand, width, 2.0f32.mul_add(PAD, SLOT));
        for n in 0..dice {
            layout.put(
                Anchor::HandDie(n),
                Rect::new(units(n).mul_add(SLOT + HAND_GAP, PAD), PAD, SLOT, SLOT),
            );
        }
        layout
    }

    /// The tilt dial on the left; the speed scale, the tokens and the notes on the right.
    fn instruments(&self, focus: usize, retry: usize) -> BoardLayout {
        let right = PAD + DIAL + 12.0;
        let notes_w = (INSTRUMENTS_W - right - PAD - 6.0) / 2.0;
        let mut layout = BoardLayout::new(Board::Instruments, INSTRUMENTS_W, 156.0);
        layout.put(Anchor::TiltDial, Rect::new(PAD, PAD, DIAL, DIAL));
        layout.put(
            Anchor::TiltNeedle,
            Rect::new(PAD + 14.0, PAD + DIAL / 2.0 - 3.0, DIAL - 28.0, 6.0),
        );
        layout.put(
            Anchor::Note(Note::Tilt),
            Rect::new(PAD, PAD + DIAL + 6.0, DIAL, 20.0),
        );
        layout.put(
            Anchor::Note(Note::Drag),
            Rect::new(right, PAD, INSTRUMENTS_W - right - PAD, 18.0),
        );
        for (n, speed) in SPEEDS.enumerate() {
            let left = units(n).mul_add(CELL + 2.0, right);
            layout.put(Anchor::SpeedCell(speed), Rect::new(left, 30.0, CELL, CELL));
        }
        for n in 0..focus {
            let left = units(n).mul_add(TOKEN + 4.0, right);
            layout.put(Anchor::FocusToken(n), Rect::new(left, 64.0, TOKEN, TOKEN));
        }
        for n in 0..retry {
            let left = units(n).mul_add(TOKEN + 4.0, right + notes_w + 6.0);
            layout.put(Anchor::RetryToken(n), Rect::new(left, 64.0, TOKEN, TOKEN));
        }
        let column = |n: f32| n.mul_add(notes_w + 6.0, right);
        layout.put(
            Anchor::Note(Note::Round),
            Rect::new(column(0.0), 100.0, notes_w, 20.0),
        );
        layout.put(
            Anchor::Note(Note::Brakes),
            Rect::new(column(1.0), 100.0, notes_w, 20.0),
        );
        layout.put(
            Anchor::Note(Note::Supply),
            Rect::new(column(0.0), 126.0, notes_w, 20.0),
        );
        layout.put(
            Anchor::Note(Note::Crew),
            Rect::new(column(1.0), 126.0, notes_w, 20.0),
        );
        layout
    }

    fn modules(&self, rows: &[Row]) -> BoardLayout {
        Self::modules_with_card_size(rows, None)
    }
}

impl CodeLayout {
    pub(crate) fn modules_with_card_size(
        rows: &[Row],
        card_size: Option<(f32, f32)>,
    ) -> BoardLayout {
        let mut anchors = Vec::new();
        let mut top = PAD;
        let (mut badges, mut cards) = (0, 0);
        let inner = MODULES_W - 2.0 * PAD;
        for row in rows {
            let used = match *row {
                Row::Widget { tag, cells } => {
                    anchors.push((Anchor::Module(tag), Rect::new(PAD, top, inner, WIDGET_H)));
                    anchors.push((
                        Anchor::ModuleReadout(tag),
                        Rect::new(PAD + 130.0, top + 4.0, inner - 138.0, 18.0),
                    ));
                    let room = inner - 12.0 - units(cells.saturating_sub(1)) * 3.0;
                    let width = (room / units(cells.max(1))).min(cell_width(tag));
                    for n in 0..cells {
                        let left = units(n).mul_add(width + 3.0, PAD + 6.0);
                        anchors.push((
                            Anchor::ModuleCell(tag, n),
                            Rect::new(left, top + 26.0, width, MODULE_CELL_H),
                        ));
                    }
                    WIDGET_H
                }
                Row::Badges(count) => {
                    let (rects, used) = grid(count, BADGES_PER_ROW, BADGE_H, top);
                    for rect in rects {
                        anchors.push((Anchor::Badge(badges), rect));
                        badges += 1;
                    }
                    used
                }
                Row::Cards(count) => {
                    let size = card_size.unwrap_or((CARD_DISPLAY_WIDTH, CARD_DISPLAY_HEIGHT));
                    let scale = (CARD_DISPLAY_WIDTH / size.0)
                        .max(CARD_DISPLAY_HEIGHT / size.1)
                        .max(1.0);
                    let (rects, used) = card_grid(count, (size.0 * scale, size.1 * scale), top);
                    for rect in rects {
                        anchors.push((Anchor::Card(cards), rect));
                        anchors.push((
                            Anchor::CardTitle(cards),
                            Rect::new(
                                rect.x + rect.w * 0.18,
                                rect.y + rect.h * 0.04,
                                rect.w * 0.64,
                                rect.h * 0.18,
                            ),
                        ));
                        anchors.push((
                            Anchor::CardDescription(cards),
                            Rect::new(
                                rect.x + rect.w * 0.03,
                                rect.y + rect.h * 0.21,
                                rect.w * 0.94,
                                rect.h * 0.76,
                            ),
                        ));
                        for (seat, center_x) in [
                            (glide_path_rules::Seat::Captain, 88.5 / 522.0),
                            (glide_path_rules::Seat::FirstOfficer, 433.5 / 522.0),
                        ] {
                            let (w, h) = (rect.w * 92.0 / 522.0, rect.h * 92.0 / 344.0);
                            anchors.push((
                                Anchor::CardDie(cards, seat),
                                Rect::new(
                                    rect.x + rect.w * center_x - w / 2.0,
                                    rect.y + rect.h * 265.0 / 344.0 - h / 2.0,
                                    w,
                                    h,
                                ),
                            ));
                        }
                        cards += 1;
                    }
                    used
                }
            };
            top += used + GAP;
        }
        let height = if rows.is_empty() {
            0.0
        } else {
            top - GAP + PAD
        };
        let width = anchors
            .iter()
            .map(|(_, rect)| rect.x + rect.w + PAD)
            .fold(MODULES_W, f32::max);
        let mut layout = BoardLayout::new(Board::Modules, width, height);
        for (anchor, rect) in anchors {
            layout.put(anchor, rect);
        }
        layout
    }
}

#[cfg(test)]
mod tests {
    use super::{CARD_DISPLAY_HEIGHT, CARD_DISPLAY_WIDTH, CardLayout, CardTitleLayout};
    use glide_path_rules::AbilityId;

    #[test]
    fn built_in_card_layouts_start_from_skin_defaults_and_fit_all_descriptions()
    -> Result<(), String> {
        let expected = [
            (AbilityId::Adaptation, 25.0, 120.0),
            (AbilityId::Mastery, 25.0, 120.0),
            (AbilityId::Synchronisation, 18.0, 154.0),
            (AbilityId::Anticipation, 25.0, 120.0),
            (AbilityId::WorkingTogether, 15.0, 112.0),
            (AbilityId::Control, 25.0, 120.0),
        ];
        let defaults = CardLayout::default();
        assert_eq!(defaults.text, (22.0, 78.0, 419.0, 120.0));
        assert_eq!(defaults.captain, (79.0, 236.0));
        assert_eq!(defaults.first_officer, (385.0, 236.0));

        for (ability, font, height) in expected {
            let layout = CardLayout::for_ability(ability);
            assert_eq!(layout.font, font, "{ability:?}");
            assert_eq!(layout.text.3, height, "{ability:?}");
            layout.check()?;
        }

        let working_together = CardLayout::for_ability(AbilityId::WorkingTogether);
        let die_height = CARD_DISPLAY_HEIGHT * 92.0 / 344.0;
        assert!(
            working_together.text.1 + working_together.text.3
                <= working_together.captain.1 - die_height / 2.0
        );
        assert!(working_together.first_officer.0 <= CARD_DISPLAY_WIDTH);
        Ok(())
    }

    #[test]
    fn built_in_card_title_uses_default_skin_geometry() -> Result<(), String> {
        let title = CardTitleLayout::default();
        assert_eq!(title.text, (88.0, 11.0, 288.0, 52.0));
        assert_eq!(title.font, 28.0);
        title.check()?;
        Ok(())
    }

    #[test]
    fn traffic_cells_are_stable_row_major_and_bucketed_for_the_full_rules_range() {
        let region = Rect::new(0.0, 0.0, 100.0, 100.0);
        assert_eq!(traffic_grid(region, 0, (20.0, 20.0)), Vec::new());
        let first = traffic_grid(region, 4, (20.0, 20.0));
        assert_eq!(
            first.iter().map(|r| (r.x, r.y)).collect::<Vec<_>>(),
            [(15.0, 15.0), (65.0, 15.0), (15.0, 65.0), (65.0, 65.0)]
        );
        let mut previous = Vec::new();
        for count in 1_u8..=u8::MAX {
            let cells = traffic_grid(region, count, (20.0, 20.0));
            assert_eq!(cells.len(), usize::from(count));
            assert_eq!(
                cells.iter().map(|r| (r.w, r.h)).collect::<Vec<_>>(),
                vec![(20.0, 20.0); cells.len()]
            );
            if count % 4 != 1 {
                assert_eq!(cells.get(..previous.len()), Some(previous.as_slice()));
            } else if let Some(old) = previous.first() {
                assert_ne!(cells.first(), Some(old));
            }
            assert!(cells.windows(2).all(|pair| {
                pair.first()
                    .zip(pair.get(1))
                    .is_some_and(|(a, b)| b.y > a.y || ((b.y - a.y).abs() < 0.0001 && b.x > a.x))
            }));
            previous = cells;
        }
    }

    #[test]
    fn traffic_grid_uses_token_aspect_and_preserves_oversized_physical_dimensions() {
        let region = Rect::new(0.0, 0.0, 120.0, 120.0);
        let wide = traffic_grid(region, 4, (40.0, 10.0));
        let tall = traffic_grid(region, 4, (10.0, 40.0));
        assert!(wide.windows(2).all(|p| {
            p.first()
                .zip(p.get(1))
                .is_some_and(|(a, b)| (a.x - b.x).abs() < 0.0001 && b.y > a.y)
        }));
        assert!(tall.windows(2).all(|p| {
            p.first()
                .zip(p.get(1))
                .is_some_and(|(a, b)| (a.y - b.y).abs() < 0.0001 && b.x > a.x)
        }));
        let huge = traffic_grid(region, 4, (200.0, 200.0));
        assert_eq!(
            huge.iter().map(|r| (r.w, r.h)).collect::<Vec<_>>(),
            vec![(200.0, 200.0); huge.len()]
        );
        assert!(huge.iter().any(|r| !r.inside(&region)));
    }

    use glide_path_rules::{Catalogue, Scenario};

    use super::*;

    fn scenario(id: &str) -> Result<Scenario, String> {
        let catalogue =
            Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
                .map_err(|e| e.to_string())?;
        catalogue.scenario(id).map_err(|e| e.to_string())
    }

    /// Every anchor lies on the board.
    fn all_inside(layout: &BoardLayout) -> bool {
        let board = Rect::new(0.0, 0.0, layout.width, layout.height);
        layout.anchors().iter().all(|(_, rect)| rect.inside(&board))
    }

    /// No two anchors picked by `pick` overlap.
    fn apart(layout: &BoardLayout, pick: impl Fn(&Anchor) -> bool) -> bool {
        let rects: Vec<Rect> = layout
            .anchors()
            .iter()
            .filter(|(a, _)| pick(a))
            .map(|(_, r)| *r)
            .collect();
        rects
            .iter()
            .enumerate()
            .all(|(i, a)| rects.iter().skip(i + 1).all(|b| !a.overlaps(b)))
    }

    #[test]
    fn every_route_segment_has_a_tile() -> Result<(), String> {
        for id in ["S00", "S02", "S13"] {
            let route = scenario(id)?.route;
            let layout = CodeLayout.route(&route);
            for index in 0..route.segments.len() {
                for anchor in [Anchor::Segment(index), Anchor::SegmentTraffic(index)] {
                    assert!(layout.get(anchor).is_some(), "{id}: {anchor:?}");
                }
            }
            assert!(layout.get(Anchor::Segment(route.segments.len())).is_none());
            assert!(all_inside(&layout), "{id}");
            assert!(apart(&layout, |a| matches!(a, Anchor::Segment(_))), "{id}");
            // The runway is at the top.
            let runway = layout
                .get(Anchor::Segment(route.runway()))
                .ok_or("no runway")?;
            let start = layout.get(Anchor::Segment(0)).ok_or("no start")?;
            assert!(runway.y < start.y, "{id}");
        }
        Ok(())
    }

    #[test]
    fn every_descent_step_and_its_weather_has_a_spot() -> Result<(), String> {
        let descent = scenario("S13")?.descent;
        let layout = CodeLayout.descent(&descent);
        for (index, step) in descent.steps.iter().enumerate() {
            assert!(layout.get(Anchor::Step(index)).is_some());
            assert!(layout.get(Anchor::StepFirst(index)).is_some());
            for k in 0..step.weather.len() {
                assert!(
                    layout.get(Anchor::StepWeather(index, k)).is_some(),
                    "{index} {k}"
                );
            }
            assert!(
                layout
                    .get(Anchor::StepWeather(index, step.weather.len()))
                    .is_none()
            );
        }
        assert!(all_inside(&layout));
        assert!(apart(&layout, |a| matches!(a, Anchor::Step(_))));
        Ok(())
    }

    #[test]
    fn every_slot_has_a_spot_and_a_light() -> Result<(), String> {
        // S00: the base panel; S11: Icy Runway's eight rungs; S06: fault tokens.
        for id in ["S00", "S11", "S06", "S04"] {
            let scenario = scenario(id)?;
            let (engine, _) =
                tabletop_core::Engine::<glide_path_rules::GlidePath>::new(scenario, 1)
                    .map_err(|e| e.to_string())?;
            let panel = engine.view(glide_path_rules::Seat::Captain).panel;
            let layout = CodeLayout.panel(&panel);
            for slot in &panel.slots {
                assert!(
                    layout.get(Anchor::Slot(slot.id)).is_some(),
                    "{id}: {}",
                    slot.id
                );
                assert!(
                    layout.get(Anchor::SlotLight(slot.id)).is_some(),
                    "{id}: {}",
                    slot.id
                );
                assert!(
                    layout.get(Anchor::Station(slot.id.station)).is_some(),
                    "{id}: {}",
                    slot.id.station
                );
            }
            assert!(all_inside(&layout), "{id}");
            assert!(apart(&layout, |a| matches!(a, Anchor::Slot(_))), "{id}");
            assert!(apart(&layout, |a| matches!(a, Anchor::Station(_))), "{id}");
            assert!(layout.width <= PANEL_W + PAD, "{id}: {}", layout.width);
        }
        Ok(())
    }

    #[test]
    fn the_modules_board_stacks_its_rows() {
        let rows = [
            Row::Widget {
                tag: ModuleTag::Fuel,
                cells: 20,
            },
            Row::Widget {
                tag: ModuleTag::SystemFaults,
                cells: 6,
            },
            Row::Badges(5),
            Row::Cards(4),
        ];
        let layout = CodeLayout.modules(&rows);
        let board = Rect::new(0.0, 0.0, layout.width, layout.height);
        let mut placed: Vec<Rect> = Vec::new();
        for (anchor, rect) in layout.anchors().iter().skip(1) {
            assert!(rect.inside(&board), "{anchor:?} {rect:?}");
            // Plates hold their cells and readouts; the rest must not overlap.
            if !matches!(
                anchor,
                Anchor::Module(_)
                    | Anchor::CardTitle(_)
                    | Anchor::CardDescription(_)
                    | Anchor::CardDie(..)
            ) {
                assert!(!placed.iter().any(|p| p.overlaps(rect)), "{anchor:?}");
                placed.push(*rect);
            }
            if let Anchor::CardTitle(index)
            | Anchor::CardDescription(index)
            | Anchor::CardDie(index, _) = anchor
            {
                assert!(
                    layout
                        .get(Anchor::Card(*index))
                        .is_some_and(|card| rect.inside(&card))
                );
            }
        }
        assert!(
            layout
                .get(Anchor::ModuleCell(ModuleTag::Fuel, 19))
                .is_some()
        );
        assert!(layout.get(Anchor::Badge(4)).is_some());
        assert!(layout.get(Anchor::Card(3)).is_some());
        assert!(layout.get(Anchor::Card(4)).is_none());
        assert!(CodeLayout.modules(&[]).height.abs() < f32::EPSILON);
    }

    #[test]
    fn the_instruments_have_every_spot() {
        let layout = CodeLayout.instruments(3, 2);
        for speed in SPEEDS {
            assert!(layout.get(Anchor::SpeedCell(speed)).is_some(), "{speed}");
        }
        assert!((0..3).all(|n| layout.get(Anchor::FocusToken(n)).is_some()));
        assert!((0..2).all(|n| layout.get(Anchor::RetryToken(n)).is_some()));
        assert!(layout.get(Anchor::RetryToken(2)).is_none());
        for note in [
            Note::Tilt,
            Note::Drag,
            Note::Round,
            Note::Brakes,
            Note::Supply,
            Note::Crew,
        ] {
            assert!(layout.get(Anchor::Note(note)).is_some(), "{note:?}");
        }
        assert!(all_inside(&layout));
        assert!(apart(&layout, |a| !matches!(
            a,
            Anchor::Board | Anchor::TiltNeedle
        )));
    }

    #[test]
    fn every_bundled_panel_fits_beside_the_tracks() -> Result<(), String> {
        let catalogue =
            Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
                .map_err(|e| e.to_string())?;
        for info in catalogue.scenarios() {
            let scenario = catalogue.scenario(&info.id).map_err(|e| e.to_string())?;
            let (engine, _) =
                tabletop_core::Engine::<glide_path_rules::GlidePath>::new(scenario, 1)
                    .map_err(|e| e.to_string())?;
            let layout = CodeLayout.panel(&engine.view(glide_path_rules::Seat::Captain).panel);
            // With the instruments and the hand under it, the column fits a 800 px window.
            assert!(layout.height <= 440.0, "{}: {}", info.id, layout.height);
        }
        Ok(())
    }

    #[test]
    fn the_hand_has_a_spot_per_die() {
        let layout = CodeLayout.hand(4);
        assert!((0..4).all(|n| layout.get(Anchor::HandDie(n)).is_some()));
        assert!(layout.get(Anchor::HandDie(4)).is_none());
        assert!(all_inside(&layout));
        assert!(apart(&layout, |a| matches!(a, Anchor::HandDie(_))));
        assert!(CodeLayout.hand(0).width > 0.0);
    }

    #[test]
    fn hand_dice_have_extra_spacing_without_resizing_them() -> Result<(), String> {
        let layout = CodeLayout.hand(2);
        let first = layout.get(Anchor::HandDie(0)).ok_or("first die")?;
        let second = layout.get(Anchor::HandDie(1)).ok_or("second die")?;
        assert_eq!(first.w, SLOT);
        assert_eq!(second.x - (first.x + first.w), SLOT_GAP + 6.0);
        Ok(())
    }
}
