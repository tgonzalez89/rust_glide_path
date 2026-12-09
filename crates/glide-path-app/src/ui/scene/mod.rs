//! The scene: what the cockpit shows, as elements on boards, built from a view and the acting
//! seat's choices. Plain Rust, no Bevy types, so it is tested without a window.
//!
//! Each [`Element`] says what it is (an [`ArtKey`]), its text, how it looks right now
//! ([`Look`]), the anchor it sits on, what clicking it does, and a hint for the pointer. Steps
//! with no spot on a board are [`Prompt`]s. A choice the boards and prompts do not offer becomes
//! a fallback prompt; the graphical choice list also exposes the current legal options.

mod boards;
mod debrief;
mod hints;
mod modules;
#[cfg(feature = "bevy")]
pub(crate) use modules::card_preview;
#[cfg(test)]
mod tests;

#[cfg(feature = "bevy")]
pub(crate) use self::debrief::{Debrief, debrief};

use glide_path_rules::{Action, CockpitView, DieId, Step};
use tabletop_core::choice::Choice;

use super::art::{Anchor, ArtKey, Board};
use super::layout::{BoardLayout, Layout, Rect};

/// How an element looks right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Look {
    /// Nothing special.
    Idle,
    /// Clicking it makes a choice.
    Playable,
    /// Chosen already, for the action being built (or the current step).
    Selected,
    /// Out of use (blocked, disabled by a fault, a die that does not count).
    Disabled,
}

/// What clicking something does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Click {
    /// Make the choice with this index in the current options.
    Pick(usize),
    /// Mark or unmark this die for a reroll.
    Mark(DieId),
    /// Choose to spend Focus before selecting an adjustment.
    Focus,
}

/// One thing on a board.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Element {
    pub(crate) art: ArtKey,
    /// Text on it (the code-drawn look shows it).
    pub(crate) label: String,
    pub(crate) look: Look,
    pub(crate) at: Anchor,
    /// What clicking it does.
    pub(crate) click: Option<Click>,
    /// How far it is turned, in degrees clockwise (the tilt dial's horizon bar).
    pub(crate) turn: f32,
    /// Visual size relative to the anchor, without changing its logical space.
    pub(crate) scale: f32,
    pub(crate) size: Option<(f32, f32)>,
    /// What it is, for the pointer.
    pub(crate) hint: String,
}

impl Element {
    fn new(art: ArtKey, label: impl Into<String>, at: Anchor) -> Self {
        Self {
            art,
            label: label.into(),
            look: Look::Idle,
            at,
            click: None,
            turn: 0.0,
            scale: 1.0,
            size: None,
            hint: String::new(),
        }
    }

    const fn look(mut self, look: Look) -> Self {
        self.look = look;
        self
    }

    fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = hint.into();
        self
    }

    /// Clickable if `pick` is a choice; looks playable then.
    fn pick(self, pick: Option<usize>) -> Self {
        match pick {
            Some(index) => self.click(Click::Pick(index)),
            None => self,
        }
    }

    fn click(mut self, click: Click) -> Self {
        if self.look == Look::Idle {
            self.look = Look::Playable;
        }
        self.click = Some(click);
        self
    }

    /// The choice clicking it makes, if any.
    const fn picks(&self) -> Option<usize> {
        match self.click {
            Some(Click::Pick(index)) => Some(index),
            _ => None,
        }
    }
}

/// A button for a step with no spot on a board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Prompt {
    pub(crate) label: String,
    pub(crate) click: Click,
    /// Not a planned prompt: a choice nothing else offered.
    pub(crate) fallback: bool,
}

/// A board's layout and the elements on it, back to front.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BoardScene {
    pub(crate) layout: BoardLayout,
    pub(crate) elements: Vec<Element>,
}

impl BoardScene {
    fn new(layout: BoardLayout) -> Self {
        let plate = Element::new(
            layout.artwork.unwrap_or(ArtKey::Plate(layout.board)),
            "",
            Anchor::Board,
        );
        Self {
            layout,
            elements: vec![plate],
        }
    }

    /// Where `element` goes (`None` if the layout has no such anchor).
    pub(crate) fn rect(&self, element: &Element) -> Option<Rect> {
        self.layout.get(element.at).map(|rect| {
            if let Some((w, h)) = element.size {
                Rect::new(
                    rect.x + (rect.w - w) / 2.0,
                    rect.y + (rect.h - h) / 2.0,
                    w,
                    h,
                )
            } else {
                rect.scaled(element.scale)
            }
        })
    }

    /// Drawing bounds include out-of-board anchors and rotated pieces, without moving the board origin.
    pub(crate) fn bounds(&self) -> Rect {
        let whole = Rect::new(0.0, 0.0, self.layout.width, self.layout.height);
        let bounds = self
            .layout
            .anchors()
            .iter()
            .filter(|(anchor, _)| !matches!(anchor, Anchor::IcyOrigin | Anchor::ModuleOrigin(_)))
            .fold(whole, |bounds, (_, rect)| bounds.union(*rect));
        self.elements
            .iter()
            .filter_map(|element| self.rect(element).map(|rect| rect.turned(element.turn)))
            .fold(bounds, Rect::union)
    }
}

/// The whole cockpit.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Scene {
    pub(crate) main: Option<BoardScene>,
    pub(crate) track_frame: BoardScene,
    pub(crate) route: BoardScene,
    pub(crate) route_overview: BoardScene,
    pub(crate) descent: BoardScene,
    pub(crate) route_current: usize,
    pub(crate) descent_current: usize,
    pub(crate) panel: BoardScene,
    pub(crate) hand: BoardScene,
    pub(crate) instruments: BoardScene,
    /// Module widgets, badges and ability cards (only the plate when there are none).
    pub(crate) modules: BoardScene,
    /// Illustrated boards for active modules, when supported by the skin.
    pub(crate) module_boards: Vec<BoardScene>,
    /// Buttons for the steps the boards do not offer.
    pub(crate) prompts: Vec<Prompt>,
    /// What to do now, in a few words.
    pub(crate) guide: String,
    pub(crate) main_tokens: String,
}

impl Scene {
    fn resolve_components(&mut self, layout: &impl Layout) {
        let boards = [
            &mut self.track_frame,
            &mut self.route,
            &mut self.route_overview,
            &mut self.descent,
            &mut self.panel,
            &mut self.hand,
            &mut self.instruments,
            &mut self.modules,
        ];
        for board in boards
            .into_iter()
            .chain(self.main.iter_mut())
            .chain(&mut self.module_boards)
        {
            for element in &mut board.elements {
                let turn = board.layout.turn(element.at);
                if turn != 0.0 && !matches!(element.art, ArtKey::Axis | ArtKey::WindPlane) {
                    element.turn = turn;
                }
                if let Some(base) = board.layout.get(element.at) {
                    if matches!(element.at, Anchor::Card(_) | Anchor::CardDie(..)) {
                        continue;
                    }
                    let art = match (element.art, element.at) {
                        // Printed spaces use a transparent overlay, but remain die-sized targets.
                        (ArtKey::RouteSpace, Anchor::Slot(_)) => ArtKey::Slot(None),
                        _ => element.art,
                    };
                    let rect = layout.component_rect(art, base);
                    if rect != base {
                        element.size = Some((rect.w, rect.h));
                    }
                }
            }
        }
    }
    /// Bounds of the main board, tracks and explicitly positioned modules.
    #[cfg(any(feature = "bevy", test))]
    pub(crate) fn frame_bounds(&self) -> Rect {
        let main = self.main.as_ref().unwrap_or(&self.track_frame);
        let preview = self.preview_height();
        let whole = Rect::new(
            0.0,
            0.0,
            main.layout.width,
            preview + main.layout.height + self.track_tail_height(),
        );
        let mut bounds = main.bounds();
        bounds.y += preview;
        let mut bounds = whole.union(bounds);
        for module in &self.module_boards {
            if let Some(origin) = self.module_origin(module.layout.board) {
                let mut module_bounds = module.bounds();
                module_bounds.x += origin.x;
                module_bounds.y += preview + origin.y;
                bounds = bounds.union(module_bounds);
            }
        }
        for track in [&self.route, &self.descent] {
            if let Some((x, y)) = self.track_position(track.layout.board) {
                let mut track_bounds = track.bounds();
                track_bounds.x += x;
                track_bounds.y += y;
                bounds = bounds.union(track_bounds);
            }
        }
        bounds
    }

    #[cfg(any(feature = "bevy", test))]
    pub(crate) fn module_origin(&self, board: Board) -> Option<Rect> {
        self.main.as_ref()?.layout.get(board.origin()?)
    }

    #[cfg(feature = "bevy")]
    pub(crate) fn unplaced_module(&self, board: Board) -> Option<&BoardScene> {
        self.module_board(board)
            .filter(|_| self.module_origin(board).is_none())
    }
    /// Every board.
    pub(crate) fn boards(&self) -> Vec<&BoardScene> {
        let mut boards = vec![
            &self.track_frame,
            &self.route,
            &self.route_overview,
            &self.descent,
            &self.panel,
            &self.hand,
            &self.instruments,
            &self.modules,
        ];
        if let Some(main) = &self.main {
            boards.push(main);
        }
        boards.extend(&self.module_boards);
        boards
    }

    pub(crate) fn module_board(&self, board: Board) -> Option<&BoardScene> {
        self.module_boards
            .iter()
            .find(|scene| scene.layout.board == board)
    }

    /// The top of a track when its current space is in the frame.
    pub(crate) fn track_top(&self, board: Board) -> Option<f32> {
        self.track_position(board).map(|(_, y)| y)
    }

    pub(crate) fn preview_height(&self) -> f32 {
        [
            (Board::Route, &self.route.layout, Anchor::Segment(0)),
            (Board::Descent, &self.descent.layout, Anchor::Step(0)),
        ]
        .into_iter()
        .filter_map(|(board, layout, first)| {
            layout
                .get(first)
                .zip(self.track_window(board))
                .map(|(cell, window)| -super::layout::track_offset(window, cell).1)
        })
        .fold(0.0, f32::max)
    }

    /// Space needed below the board when the last track spaces reach the openings.
    #[cfg(any(feature = "bevy", test))]
    pub(crate) fn track_tail_height(&self) -> f32 {
        let frame = &self.main.as_ref().unwrap_or(&self.track_frame).layout;
        [
            (Board::Route, &self.route.layout),
            (Board::Descent, &self.descent.layout),
        ]
        .into_iter()
        .filter_map(|(board, layout)| {
            let top_cell = layout
                .anchors()
                .iter()
                .filter_map(|(anchor, rect)| match (board, anchor) {
                    (Board::Route, Anchor::Segment(_)) | (Board::Descent, Anchor::Step(_)) => {
                        Some(*rect)
                    }
                    _ => None,
                })
                .min_by(|a, b| a.y.total_cmp(&b.y))?;
            let window = self.track_window(board)?;
            Some(layout.height + super::layout::track_offset(window, top_cell).1 - frame.height)
        })
        .fold(0.0, f32::max)
    }

    pub(crate) fn track_position(&self, board: Board) -> Option<(f32, f32)> {
        let (layout, current) = match board {
            Board::Route => (&self.route.layout, Anchor::Segment(self.route_current)),
            Board::Descent => (&self.descent.layout, Anchor::Step(self.descent_current)),
            _ => return None,
        };
        let window = self.track_window(board)?;
        let cell = layout.get(current)?;
        let (x, y) = super::layout::track_offset(window, cell);
        Some((x, self.preview_height() + y))
    }

    pub(crate) fn track_window(&self, board: Board) -> Option<Rect> {
        let opening = match board {
            Board::Route => Anchor::ApproachWindow,
            Board::Descent => Anchor::DescentWindow,
            _ => return None,
        };
        self.main
            .as_ref()
            .unwrap_or(&self.track_frame)
            .layout
            .get(opening)
    }
}

/// What the scene is built from, besides the layout.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Input<'a> {
    pub(crate) view: &'a CockpitView,
    /// The acting seat's options after `steps` (empty when nobody here acts on this view).
    pub(crate) choices: &'a [Choice<Step, Action>],
    /// The steps chosen so far.
    pub(crate) steps: &'a [Step],
    /// The dice marked for a reroll.
    pub(crate) marked: &'a [DieId],
}

impl Input<'_> {
    /// The first choice whose step matches.
    fn find(&self, want: impl Fn(&Step) -> bool) -> Option<usize> {
        self.choices.iter().position(|c| want(c.step()))
    }

    /// Whether this is a reroll decision (dice are marked, then confirmed).
    fn rerolling(&self) -> bool {
        self.choices
            .iter()
            .any(|c| matches!(c.step(), Step::Reroll(_)))
    }

    fn can_focus(&self) -> bool {
        self.choices
            .iter()
            .any(|choice| matches!(choice.step(), Step::Focus(value) if *value != 0))
    }

    /// The die chosen first in the action being built.
    fn die(&self) -> Option<u8> {
        self.steps.iter().find_map(|step| match step {
            Step::Die(die) => Some(die.value),
            _ => None,
        })
    }
}

/// Build the scene.
pub(crate) fn build(input: Input<'_>, layout: &impl Layout) -> Scene {
    let main_layout = layout.main(input.view);
    let mut panel = input.view.panel.clone();
    let main = main_layout.map(|main_layout| {
        let mut common = panel.clone();
        common
            .slots
            .retain(|slot| super::layout::main_station(slot.id.station));
        panel
            .slots
            .retain(|slot| !super::layout::main_station(slot.id.station));
        boards::main(input, main_layout, &common)
    });
    let mut module_boards = Vec::new();
    if main.is_some() {
        for kind in Board::MODULES {
            let Some(module_layout) = layout.module_board(kind, input.view) else {
                continue;
            };
            let station = match kind {
                Board::Fuel => Some(glide_path_rules::StationKind::Fuel),
                Board::Trainee => Some(glide_path_rules::StationKind::Training),
                Board::Icy => Some(glide_path_rules::StationKind::IcyRung),
                Board::Faults => Some(glide_path_rules::StationKind::Fault),
                _ => None,
            };
            let mut selected = panel.clone();
            selected
                .slots
                .retain(|slot| Some(slot.id.station) == station);
            if kind == Board::Faults {
                selected.slots.retain(|slot| {
                    input.view.modules.faults.as_ref().is_some_and(|faults| {
                        faults.active.iter().any(|fault| fault.slot() == slot.id)
                    })
                });
            }
            panel.slots.retain(|slot| Some(slot.id.station) != station);
            module_boards.push(boards::module_board(input, module_layout, &selected));
        }
    }
    let illustrated: Vec<Board> = module_boards
        .iter()
        .map(|board| board.layout.board)
        .collect();
    let mut scene = Scene {
        main,
        track_frame: BoardScene::new(layout.track_frame()),
        route: boards::route(input, layout, false),
        route_overview: boards::route(input, layout, true),
        descent: boards::descent(input.view, layout),
        route_current: input.view.route.current,
        descent_current: input.view.descent.current,
        panel: boards::panel(input, layout, &panel),
        hand: boards::hand(input, layout),
        instruments: boards::instruments(input, layout),
        modules: modules::modules(input, layout, &illustrated),
        module_boards,
        prompts: prompts(input),
        guide: hints::guide(input),
        main_tokens: format!(
            "Focus: {}   Retry: {}",
            input.view.focus_tokens, input.view.retry
        ),
    };
    scene.resolve_components(layout);
    let covered = |index: usize, scene: &Scene| {
        scene
            .boards()
            .iter()
            .flat_map(|b| &b.elements)
            .filter_map(Element::picks)
            .chain(scene.prompts.iter().filter_map(|p| match p.click {
                Click::Pick(i) => Some(i),
                Click::Mark(_) | Click::Focus => None,
            }))
            .any(|i| i == index)
    };
    for (index, choice) in input.choices.iter().enumerate() {
        // Rerolls are made by marking dice and confirming.
        if matches!(choice.step(), Step::Reroll(_)) || covered(index, &scene) {
            continue;
        }
        scene.prompts.push(Prompt {
            label: choice.step().to_string(),
            click: Click::Pick(index),
            fallback: true,
        });
    }
    scene
}

/// The planned prompts: Ready, Focus, abilities, passing, and confirming a reroll.
fn prompts(input: Input<'_>) -> Vec<Prompt> {
    let mut prompts = Vec::new();
    let mut add = |label: String, index: usize| {
        prompts.push(Prompt {
            label,
            click: Click::Pick(index),
            fallback: false,
        });
    };
    for (index, choice) in input.choices.iter().enumerate() {
        match choice.step() {
            Step::Ready => add("Ready".to_owned(), index),
            Step::Focus(focus) => {
                let label = match input.die() {
                    Some(value) => {
                        let placed = i16::from(value) + i16::from(*focus);
                        if *focus == 0 {
                            format!("Place as {placed} (no Focus)")
                        } else {
                            format!("Place as {placed} (Focus {focus:+})")
                        }
                    }
                    None => choice.step().to_string(),
                };
                add(label, index);
            }
            Step::Ability(ability) => add(format!("Use {ability}"), index),
            Step::DeclineAbility => add("Decline ability".to_owned(), index),
            // Some route spaces are behind the frame or above the clipped preview.
            _ => {}
        }
    }
    if input.rerolling() {
        let mut marked: Vec<DieId> = input.marked.to_vec();
        marked.sort_unstable();
        let matching = input.find(|step| match step {
            Step::Reroll(dice) => {
                let mut dice = dice.clone();
                dice.sort_unstable();
                dice == marked
            }
            _ => false,
        });
        if let Some(index) = matching {
            let label = if marked.is_empty() {
                "Keep all dice".to_owned()
            } else {
                format!("Reroll the {} marked", marked.len())
            };
            add(label, index);
        }
    }
    prompts
}
