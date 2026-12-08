//! What the window shows, shared between the systems, and the UI components.

use std::net::IpAddr;
use std::sync::Mutex;

use bevy::prelude::*;
use glide_path_rules::{DieId, Seat};
use tabletop_menu::Menu;
use tabletop_session::Ask;
use tabletop_table::{LEFT_GAME, ShareInfo};

use crate::flight::{Flight, Line};
use crate::menu::{Act, GameKind, GpMenu, MenuAction, Screen};
use crate::setup::{self, Pending, Table};
use crate::ui::scene::Scene;

/// How many narration lines a game keeps.
const LOG_LINES: usize = 200;

/// Everything the systems share. A mutex makes the channels inside `Sync` for Bevy.
#[derive(Resource)]
pub(super) struct Shared(pub(super) Mutex<State>);

#[derive(Debug)]
pub(super) struct State {
    pub(super) menu: Menu<GpMenu>,
    pub(super) phase: Phase,
    /// Bumped whenever the screen must be rebuilt for a reason the menu does not know.
    pub(super) phase_id: u64,
    /// Outline every anchor on the boards (F3), to check hand-drawn plates.
    pub(super) show_anchors: bool,
    /// A skin choice was explicitly made, even if it matches the current choice.
    pub(super) skin_selection_dirty: bool,
}

/// What the window is doing.
#[derive(Debug)]
pub(super) enum Phase {
    /// The menus.
    Menu,
    /// A game is being set up.
    Waiting(Box<Waiting>),
    /// A game is on (or just ended: the after-game menu shows next to the cockpit).
    Playing(Box<Playing>),
}

/// A game being set up.
#[derive(Debug)]
pub(super) struct Waiting {
    pub(super) pending: Pending,
    pub(super) kind: GameKind,
    /// The progress messages so far.
    pub(super) progress: Vec<String>,
    /// Addresses to share, when hosting.
    pub(super) share: Option<ShareInfo>,
    /// The address last copied to the clipboard, to confirm it on its button.
    pub(super) copied: Option<IpAddr>,
    /// The game may start before the other pilot is back.
    pub(super) early: bool,
}

/// What covers the cockpit, if anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Overlay {
    /// Nothing: the cockpit and the choices.
    None,
    /// Hot-seat: hand the device to this pilot before showing their dice.
    Curtain(Seat),
    /// The in-game menu (Escape).
    Menu,
    /// Asking for a save name.
    Save,
}

/// A game on screen.
#[derive(Debug)]
pub(super) struct Playing {
    pub(super) table: Table,
    pub(super) flight: Flight,
    pub(super) kind: GameKind,
    /// The narration, oldest first.
    pub(super) log: Vec<Line>,
    /// Most recent live skin warning, also retained in the narration.
    pub(super) skin_warning: Option<String>,
    pub(super) skin_reported: std::collections::HashSet<String>,
    /// How the game ended, once it has.
    pub(super) result: Option<String>,
    pub(super) overlay: Overlay,
    /// Show the drawn cockpit (the default) instead of the text one.
    pub(super) drawn: bool,
    /// The player has chosen to spend Focus and is choosing its adjustment.
    pub(super) choosing_focus: bool,
    /// The board's view transform, retained when the screen is rebuilt.
    pub(super) board_view: super::play::BoardView,
    /// The scene last drawn and whose cockpit it was, to animate what changes.
    pub(super) last_scene: Option<(Seat, Scene)>,
    /// The dice marked for a reroll.
    pub(super) marked: Vec<DieId>,
    /// The game was paused for an overlay and goes on when it closes.
    held: bool,
    /// What the screen was last built from, to rebuild when it changes.
    seen: (u64, bool, Option<u64>, Option<Seat>),
}

impl Playing {
    fn new(table: Table, kind: GameKind) -> Self {
        let flight = Flight::new(&table);
        Self {
            table,
            flight,
            kind,
            log: Vec::new(),
            skin_warning: None,
            skin_reported: std::collections::HashSet::new(),
            result: None,
            overlay: Overlay::None,
            drawn: true,
            choosing_focus: false,
            board_view: super::play::BoardView::default(),
            last_scene: None,
            marked: Vec::new(),
            held: false,
            seen: (0, false, None, None),
        }
    }

    /// Add lines to the narration.
    pub(super) fn narrate(&mut self, lines: impl IntoIterator<Item = Line>) {
        self.log.extend(lines);
        let extra = self.log.len().saturating_sub(LOG_LINES);
        self.log.drain(..extra);
    }

    /// Pause a local game while an overlay is up (unless it already is).
    fn hold(&mut self) {
        if self.table.is_local() && !self.held && !self.flight.model().is_paused() {
            self.table.set_paused(true);
            self.held = true;
        }
    }

    /// Go on after an overlay, if [`Playing::hold`] paused the game.
    fn release(&mut self) {
        if self.held {
            self.table.set_paused(false);
            self.held = false;
        }
    }

    /// Show `overlay`, pausing a local game meanwhile.
    pub(super) fn open(&mut self, overlay: Overlay) {
        self.overlay = overlay;
        self.hold();
    }

    /// Back to the cockpit.
    pub(super) fn close(&mut self) {
        if let Overlay::Curtain(seat) = self.overlay {
            self.flight.handed_over(seat);
        }
        self.overlay = Overlay::None;
        self.release();
    }

    /// Apply updates and work out who acts. `true` if the screen must be rebuilt.
    pub(super) fn update(&mut self) -> bool {
        let lines = self.flight.poll(&self.table);
        let mut changed = !lines.is_empty();
        self.narrate(lines);
        if self.result.is_none() {
            self.result = self.flight.result(&self.table);
            changed |= self.result.is_some();
        }
        if self.result.is_some() {
            if self.overlay != Overlay::None {
                self.close();
            }
        } else if self.overlay == Overlay::None
            && let Some(seat) = self.flight.advance()
        {
            self.open(Overlay::Curtain(seat));
            changed = true;
        }
        let model = self.flight.model();
        let seen = (
            model.seq(),
            model.is_paused(),
            model.proposal().map(|(id, _)| id),
            self.flight.acting(),
        );
        changed |= seen != self.seen;
        // Marks belong to one decision.
        if (seen.0, seen.3) != (self.seen.0, self.seen.3) {
            self.marked.clear();
            self.choosing_focus = false;
        }
        self.seen = seen;
        changed
    }

    /// Ask the other pilot, or carry out locally, a session command; the reply is narrated.
    pub(super) fn command(&mut self, action: UiAction) {
        let paused = self.flight.model().is_paused();
        let message = match action {
            UiAction::Undo => self.table.undo(),
            UiAction::Redo => self.table.redo(),
            UiAction::TogglePause if self.table.is_local() => {
                self.held = false;
                self.table.set_paused(!paused);
                None
            }
            UiAction::Ask(ask) => self.table.ask(ask),
            UiAction::Answer(accept) => {
                if let Some(id) = self.flight.model_mut().take_request(&self.table) {
                    self.table.answer(id, accept);
                }
                None
            }
            _ => None,
        };
        self.narrate(message.map(Line::Notice));
    }

    /// Save under `name` and go back to the game.
    pub(super) fn save(&mut self, name: &str) {
        let message = self.table.save(name);
        self.narrate([Line::Notice(message)]);
        self.close();
    }
}

impl State {
    pub(super) fn new(mut menu: Menu<GpMenu>) -> Self {
        menu.spec_mut().refresh_saves();
        Self {
            menu,
            phase: Phase::Menu,
            phase_id: 0,
            show_anchors: false,
            skin_selection_dirty: false,
        }
    }

    /// Identifies what is on screen; when it changes, the screen is rebuilt.
    pub(super) fn screen_key(&self) -> (u64, u64) {
        (self.phase_id, self.menu.revision())
    }

    pub(super) fn set_phase(&mut self, phase: Phase) {
        if matches!(phase, Phase::Menu) {
            self.menu.spec_mut().refresh_saves();
        }
        self.phase = phase;
        self.phase_id += 1;
    }

    /// Carry out what a menu item asked for.
    pub(super) fn perform(&mut self, action: MenuAction, exit: &mut MessageWriter<AppExit>) {
        match self.menu.spec_mut().act(action) {
            Act::Quit => {
                exit.write(AppExit::Success);
            }
            Act::Message(message) => self.menu.set_message(Some(message)),
            Act::Start(launch, kind) => {
                let share = launch.share_info();
                let early = launch.can_start_early();
                self.menu.set_message(None);
                self.set_phase(Phase::Waiting(Box::new(Waiting {
                    pending: setup::spawn(launch),
                    kind,
                    progress: Vec::new(),
                    share,
                    copied: None,
                    early,
                })));
            }
        }
    }

    /// Setup finished: start playing `table`.
    pub(super) fn start_playing(&mut self, table: Table, kind: GameKind) {
        self.set_phase(Phase::Playing(Box::new(Playing::new(table, kind))));
    }

    /// The game ended: the after-game menu shows next to the final cockpit.
    pub(super) fn game_over(&mut self, kind: GameKind, result: String) {
        self.menu.spec_mut().refresh_saves();
        self.menu.spec_mut().finish(kind, result);
        self.menu.show(Screen::AfterGame);
    }

    /// Leave the game on screen and show the after-game menu.
    pub(super) fn leave_game(&mut self) {
        let Phase::Playing(playing) = &self.phase else {
            return;
        };
        let (kind, hint) = (playing.kind, playing.table.leave());
        self.set_phase(Phase::Menu);
        self.game_over(kind, LEFT_GAME.to_owned());
        self.menu.set_message(hint.map(str::to_owned));
    }
}

/// What a button does.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum UiAction {
    /// Activate menu item `n`: follow a link, run an action, or step a choice forward.
    MenuItem(usize),
    /// Pick a given option of a choice item.
    Choose { item: usize, option: usize },
    /// Stop setting up the game.
    CancelWaiting,
    /// Start before the other pilot is back.
    StartNow,
    /// Copy an address to the clipboard.
    Copy(IpAddr),
    /// Choose option `n` of the acting seat's next step.
    Pick(usize),
    /// Undo the last step of the action being built.
    StepBack,
    /// Go ahead with an action the game warned about.
    Confirm,
    /// Hot-seat: the pilot named on the curtain is looking.
    HandedOver,
    /// Hot-seat: hand control to the other pilot.
    SwitchPilot,
    /// Pause or go on (local games).
    TogglePause,
    /// Take back a move (or ask to, over the network).
    Undo,
    /// Play a taken-back move again.
    Redo,
    /// Ask the other pilot for something.
    Ask(Ask),
    /// Answer the other pilot's request.
    Answer(bool),
    /// Open the in-game menu.
    OpenMenu,
    /// Close the in-game menu or the save form.
    CloseOverlay,
    /// Show the save form.
    OpenSave,
    /// Save under the name in the save form.
    Save,
    /// Leave the game.
    Leave,
    /// Switch between the drawn cockpit and the text one.
    ToggleDrawn,
    /// Mark or unmark a die for a reroll.
    Mark(DieId),
    /// Choose to spend Focus before selecting its adjustment.
    SelectFocus,
    /// Reset the board's zoom and pan.
    ResetBoard,
}

/// What a board element is, for the hint line; `order` puts later (higher) elements first.
#[derive(Component)]
pub(super) struct Hint {
    pub(super) text: String,
    pub(super) order: usize,
}

/// The hint line: the hint of what is under the pointer, else what to do now.
#[derive(Component)]
pub(super) struct HintText {
    pub(super) guide: String,
}

/// A text box editing the menu item with this index.
#[derive(Component)]
pub(super) struct MenuText(pub(super) usize);

/// The save form's name box.
#[derive(Component)]
pub(super) struct SaveName;

/// The root of the current screen (despawned on rebuild).
#[derive(Component)]
pub(super) struct ScreenRoot;

/// The line that shows the menu's message.
#[derive(Component)]
pub(super) struct MessageText;

/// The game's status line (refreshed every frame for the clock).
#[derive(Component)]
pub(super) struct StatusText;
