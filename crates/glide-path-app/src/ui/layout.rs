//! Where things go on each board: anchors (named rectangles) in board pixels.
//!
//! The [`Layout`] trait is the seam between the code-drawn boards and hand-drawn ones: the
//! drawing and the click handling only ever ask a [`BoardLayout`] where an anchor is.
//! [`CodeLayout`] computes the anchors from the data (N segments give N tiles, the panel's
//! stations wrap in rows); `SkinLayout` (`ui/skin.rs`) takes the anchors of hand-drawn plates
//! instead where they cover the board.

use glide_path_rules::{Descent, ModuleTag, Panel, Route, StationKind};

use super::art::Note;

use super::art::{Anchor, Board};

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

    /// Whether `self` lies within `outer`.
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
}

/// A board's size and its anchors.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BoardLayout {
    pub(crate) board: Board,
    pub(crate) width: f32,
    pub(crate) height: f32,
    anchors: Vec<(Anchor, Rect)>,
}

impl BoardLayout {
    fn new(board: Board, width: f32, height: f32) -> Self {
        Self {
            board,
            width,
            height,
            anchors: vec![(Anchor::Board, Rect::new(0.0, 0.0, width, height))],
        }
    }

    fn put(&mut self, anchor: Anchor, rect: Rect) {
        self.anchors.push((anchor, rect));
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

    /// The anchors `needed` has and `self` lacks.
    pub(crate) fn missing(&self, needed: &Self) -> Vec<Anchor> {
        needed
            .anchors
            .iter()
            .map(|(anchor, _)| *anchor)
            .filter(|anchor| self.get(*anchor).is_none())
            .collect()
    }
}

/// Gives the anchors of each board.
pub(crate) trait Layout {
    /// The route track for `route`'s segments.
    fn route(&self, route: &Route) -> BoardLayout;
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
const TILE_W: f32 = 130.0;
const TILE_H: f32 = 54.0;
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
const CARD_H: f32 = 52.0;
const CARDS_PER_ROW: usize = 3;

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

/// Anchors computed from the data, for the code-drawn boards.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct CodeLayout;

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
    /// Segments in a column, the runway at the top (the plane flies up).
    fn route(&self, route: &Route) -> BoardLayout {
        let n = route.segments.len();
        let mut layout =
            BoardLayout::new(Board::Route, 2.0f32.mul_add(PAD, TILE_W), column_height(n));
        for index in 0..n {
            let (x, y) = (PAD, tile_top(n - 1 - index));
            layout.put(Anchor::Segment(index), Rect::new(x, y, TILE_W, TILE_H));
            layout.put(
                Anchor::SegmentTraffic(index),
                Rect::new(x + 6.0, y + 16.0, 40.0, TILE_H - 22.0),
            );
            layout.put(
                Anchor::SegmentDice(index),
                Rect::new(x + 50.0, y + 6.0, 42.0, 20.0),
            );
            layout.put(
                Anchor::SegmentHeading(index),
                Rect::new(x + 50.0, y + TILE_H - 26.0, 42.0, 20.0),
            );
            layout.put(
                Anchor::PlaneSpot(index),
                Rect::new(x + TILE_W - 34.0, y + 11.0, 28.0, TILE_H - 22.0),
            );
        }
        layout
    }

    /// Steps in a column, the first at the top.
    fn descent(&self, descent: &Descent) -> BoardLayout {
        let n = descent.steps.len();
        let mut layout = BoardLayout::new(
            Board::Descent,
            2.0f32.mul_add(PAD, TILE_W),
            column_height(n),
        );
        for (index, step) in descent.steps.iter().enumerate() {
            let (x, y) = (PAD, tile_top(index));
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
        let width = slot_left(2.0 * PAD, dice.max(1)) - SLOT_GAP;
        let mut layout = BoardLayout::new(Board::Hand, width, 2.0f32.mul_add(PAD, SLOT));
        for n in 0..dice {
            layout.put(
                Anchor::HandDie(n),
                Rect::new(slot_left(PAD, n), PAD, SLOT, SLOT),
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
                    let (rects, used) = grid(count, CARDS_PER_ROW, CARD_H, top);
                    for rect in rects {
                        anchors.push((Anchor::Card(cards), rect));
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
        let mut layout = BoardLayout::new(Board::Modules, MODULES_W, height);
        for (anchor, rect) in anchors {
            layout.put(anchor, rect);
        }
        layout
    }
}

#[cfg(test)]
mod tests {
    use glide_path_rules::{Catalogue, Scenario};

    use super::*;

    fn scenario(id: &str) -> Result<Scenario, String> {
        let catalogue = Catalogue::bundled().map_err(|e| e.to_string())?;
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
                for anchor in [
                    Anchor::Segment(index),
                    Anchor::SegmentTraffic(index),
                    Anchor::PlaneSpot(index),
                ] {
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
            if !matches!(anchor, Anchor::Module(_)) {
                assert!(!placed.iter().any(|p| p.overlaps(rect)), "{anchor:?}");
                placed.push(*rect);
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
        let catalogue = Catalogue::bundled().map_err(|e| e.to_string())?;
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
}
