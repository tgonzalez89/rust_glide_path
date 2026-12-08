//! The game screen: the drawn or text cockpit, current choices and narration.

use bevy::prelude::*;
use bevy::text::TextReadWriteMode;
use glide_path_rules::{Action, Step};
use tabletop_core::choice::Choice;
use tabletop_menu::Menu;
use tabletop_session::Ask;

use super::animate::Animate;
use super::draw::{Paint, SkinArt, spawn_board, spawn_board_at_origin};
use super::screens::spawn_menu_items;
use super::state::{HintText, Overlay, Playing, SaveName, StatusText, UiAction};
use super::widgets::{button, button_sized, heading, note, text_box};
use super::{ACCENT, DIM_TEXT, ERROR_COLOR, PANEL, TEXT_COLOR};
use crate::flight::Line;
use crate::menu::GpMenu;
use crate::ui::art::{ArtKey, Board};
use crate::ui::cli::render;
use crate::ui::layout::{TRACK_FRAME_HEIGHT, TRACK_FRAME_WIDTH};
use crate::ui::motion::{self, Changes, Motion};
use crate::ui::scene::{self, Debrief, Input, Scene};
use crate::ui::skin::SkinLayout;

/// How many narration lines show under the text cockpit.
const LOG_SHOWN: usize = 12;
/// How many show beside the drawn cockpit, under the choices and the modules.
const LOG_SHOWN_SIDE: usize = 6;
/// The colour of a won flight.
const WIN: Color = Color::srgb(0.40, 0.85, 0.50);
/// Width of the right-hand column (choices, or the after-game menu).
const SIDE_WIDTH: f32 = 480.0;
/// Width of a choice button (two per row).
const CHOICE_WIDTH: f32 = 236.0;

#[derive(Debug, Clone, Copy)]
pub(super) struct BoardView {
    pub(super) zoom: f32,
    pub(super) pan: Vec2,
}

impl Default for BoardView {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan: Vec2::ZERO,
        }
    }
}

#[derive(Component)]
pub(super) struct BoardViewport;

#[derive(Component)]
pub(super) struct BoardContent;

#[derive(Component)]
pub(super) struct SideScroll;

#[derive(Component)]
pub(super) struct ChoiceScroll;

fn side_width(scene: &Scene) -> f32 {
    SIDE_WIDTH.max(scene.modules.bounds().w)
}

fn cockpit_balance(scene: &Scene) -> (f32, f32) {
    let left = scene
        .unplaced_module(Board::Fuel)
        .map_or(0.0, |board| board.bounds().w + 10.0);
    let right_modules = [Board::Wind, Board::Faults]
        .into_iter()
        .filter_map(|board| scene.unplaced_module(board))
        .map(|board| board.bounds().w)
        .fold(0.0, f32::max);
    let auxiliary = if scene.main.is_some() {
        scene.hand.bounds().w.max(scene.panel.bounds().w)
    } else {
        0.0
    };
    let right = auxiliary
        + 10.0
        + if right_modules > 0.0 {
            right_modules + 10.0
        } else {
            0.0
        };
    ((right - left).max(0.0), (left - right).max(0.0))
}

/// One line describing the game's state, with the round's clock when it runs.
pub(super) fn status_line(playing: &Playing) -> String {
    if let Some(result) = &playing.result {
        return result.clone();
    }
    let model = playing.flight.model();
    let mut text = if model.is_paused() {
        "Paused".to_owned()
    } else if let Some(seat) = playing.flight.acting() {
        format!("{seat}: your choice")
    } else if playing.flight.crew().seats.is_empty() {
        "Watching the computer pilots".to_owned()
    } else {
        "Waiting for the other pilot...".to_owned()
    };
    if let Some(left) = model.time_left() {
        text = format!("{text}   ({} s left)", left.as_secs());
    }
    text
}

/// The whole game screen, or what covers it.
pub(super) fn spawn_playing(
    parent: &mut ChildSpawnerCommands,
    playing: &Playing,
    menu: &Menu<GpMenu>,
    paint: Paint,
    scene: Option<&Scene>,
) {
    match playing.overlay {
        Overlay::Curtain(seat) => centred(parent, |c| {
            c.spawn(heading(format!("Pass to the {seat}"), 34.0));
            c.spawn(note(format!(
                "The game is paused. Go on when only the {seat} is looking at the screen."
            )));
            c.spawn(button(
                UiAction::HandedOver,
                format!("I am the {seat}: show my cockpit"),
            ));
        }),
        Overlay::Menu => centred(parent, |c| {
            c.spawn(heading("Game menu".to_owned(), 34.0));
            c.spawn(button(
                UiAction::CloseOverlay,
                "Back to the game".to_owned(),
            ));
            if playing.table.is_local() {
                c.spawn(button(UiAction::OpenSave, "Save the game".to_owned()));
            }
            c.spawn(button(UiAction::Leave, "Leave the game".to_owned()));
            c.spawn(note("Esc: back to the game".to_owned()));
        }),
        Overlay::Save => centred(parent, |c| {
            c.spawn(heading("Save the game".to_owned(), 34.0));
            c.spawn(Node {
                width: px(500),
                ..default()
            })
            .with_children(|row| {
                row.spawn((
                    text_box(playing.table.save_name(), TextReadWriteMode::Editable),
                    SaveName,
                ));
            });
            c.spawn(button(UiAction::Save, "Save".to_owned()));
            c.spawn(button(UiAction::CloseOverlay, "Cancel".to_owned()));
        }),
        Overlay::None => {
            parent
                .spawn(Node {
                    width: percent(100),
                    height: percent(100),
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::all(px(16)),
                    row_gap: px(12),
                    ..default()
                })
                .with_children(|screen| {
                    spawn_top_bar(screen, playing);
                    screen
                        .spawn(Node {
                            flex_grow: 1.0,
                            min_height: px(0),
                            column_gap: px(16),
                            ..default()
                        })
                        .with_children(|main| {
                            // A zero basis lets the column shrink and its lines wrap.
                            main.spawn(Node {
                                flex_grow: 1.0,
                                flex_basis: px(0),
                                min_width: px(0),
                                min_height: px(0),
                                flex_direction: FlexDirection::Column,
                                row_gap: px(12),
                                ..default()
                            })
                            .with_children(|left| {
                                if let Some(scene) = scene {
                                    spawn_board_view(left, playing.board_view, scene, paint);
                                } else if playing.drawn {
                                    left.spawn(note("Waiting for the game to start...".to_owned()));
                                } else {
                                    spawn_cockpit(left, playing);
                                    spawn_log(left, &playing.log, LOG_SHOWN);
                                }
                            });
                            spawn_side(main, playing, menu, scene, paint);
                        });
                });
        }
    }
}

fn spawn_board_view(
    parent: &mut ChildSpawnerCommands,
    view: BoardView,
    scene: &Scene,
    paint: Paint,
) {
    parent.spawn(button_sized(
        UiAction::ResetBoard,
        "Reset board view".to_owned(),
        px(200),
    ));
    parent
        .spawn((
            BoardViewport,
            Node {
                width: percent(100),
                flex_grow: 1.0,
                min_height: px(0),
                overflow: Overflow::clip(),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .with_children(|viewport| {
            viewport
                .spawn((
                    BoardContent,
                    Node {
                        flex_shrink: 0.0,
                        ..default()
                    },
                    UiTransform {
                        translation: Val2::px(view.pan.x, view.pan.y),
                        scale: Vec2::splat(view.zoom),
                        ..default()
                    },
                ))
                .with_children(|board| {
                    spawn_drawn(board, scene, paint);
                });
        });
}

/// The right-hand column: what to do now (or the after-game menu), then the modules board and
/// the narration beside the drawn cockpit.
fn spawn_side(
    parent: &mut ChildSpawnerCommands,
    playing: &Playing,
    menu: &Menu<GpMenu>,
    scene: Option<&Scene>,
    paint: Paint,
) {
    parent
        .spawn((
            SideScroll,
            ScrollPosition::default(),
            Node {
                width: px(scene.map_or(SIDE_WIDTH, side_width)),
                height: percent(100),
                min_height: px(0),
                overflow: Overflow::scroll_y(),
                flex_shrink: 0.0,
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(8),
                ..default()
            },
        ))
        .with_children(|side| {
            if let Some(message) = &playing.skin_warning {
                side.spawn(note(message.clone()));
            }
            if playing.result.is_some() {
                // The card says how it ended; the menu's title would repeat it.
                if let Some(debrief) = playing.flight.view().and_then(scene::debrief) {
                    spawn_debrief(side, &debrief);
                } else {
                    side.spawn(heading(menu.title(), 26.0));
                }
                spawn_menu_items(side, menu);
            } else if let Some(scene) = scene {
                spawn_actions(side, playing, scene);
            } else {
                spawn_choices(side, playing);
            }
            if let Some(scene) = scene {
                // Only the plate: nothing in play.
                if scene.modules.elements.len() > 1 {
                    spawn_board(side, &scene.modules, paint);
                }
            }
            if playing.drawn {
                spawn_log(side, &playing.log, LOG_SHOWN_SIDE);
            }
        });
}

/// Reserve enough space for every board in the drawn cockpit before scaling the UI.
pub(super) fn scene_design_size(scene: &Scene) -> Vec2 {
    let preview = scene.preview_height();
    let trainee = scene.unplaced_module(Board::Trainee);
    let fuel = scene.unplaced_module(Board::Fuel);
    let right: Vec<_> = [Board::Wind, Board::Faults]
        .into_iter()
        .filter_map(|board| scene.unplaced_module(board))
        .collect();
    let right_width = right.iter().map(|b| b.bounds().w).fold(0.0, f32::max);
    let right_height = right.iter().map(|b| b.bounds().h + 8.0).sum::<f32>();
    let centre_width = scene
        .frame_bounds()
        .w
        .max(trainee.map_or(0.0, |b| b.bounds().w));
    let centre_height = scene.frame_bounds().h + trainee.map_or(0.0, |b| b.bounds().h + 8.0);
    let auxiliary_width = if scene.main.is_some() {
        scene.hand.bounds().w.max(scene.panel.bounds().w)
    } else {
        0.0
    };
    let auxiliary_height = if scene.main.is_some() {
        scene.hand.bounds().h + scene.panel.bounds().h + 180.0
    } else {
        0.0
    };
    let (left_padding, right_padding) = cockpit_balance(scene);
    let width = fuel.map_or(0.0, |b| b.bounds().w + 10.0)
        + centre_width
        + right_width
        + auxiliary_width
        + left_padding
        + right_padding
        + side_width(scene)
        + 100.0;
    let mut height = centre_height
        .max(preview + fuel.map_or(0.0, |b| b.bounds().h))
        .max(preview + right_height)
        .max(auxiliary_height)
        + 100.0;
    if scene.main.is_none() {
        height += scene
            .panel
            .layout
            .height
            .max(scene.instruments.layout.height + scene.hand.layout.height)
            + 16.0;
    }
    Vec2::new(width, height).max(super::animate::DESIGN_SIZE)
}

/// The scene to draw (none for the text view or an overlay), and what moved since the last
/// one this pilot saw.
pub(super) fn prepare_scene(playing: &mut Playing, art: &SkinArt) -> (Option<Scene>, Changes) {
    if playing.overlay != Overlay::None {
        return (None, Changes::default());
    }
    let scene = if playing.drawn {
        drawn_scene(playing, art)
    } else {
        None
    };
    let seat = playing.flight.view().map(|view| view.me);
    let changes = match (&playing.last_scene, &scene, seat) {
        (Some((was, old)), Some(new), Some(seat)) if *was == seat => motion::changes(old, new),
        _ => Changes::default(),
    };
    playing.last_scene = scene.clone().zip(seat).map(|(scene, seat)| (seat, scene));
    (scene, changes)
}

/// The win or loss card: the outcome, why, and where the flight stood.
fn spawn_debrief(parent: &mut ChildSpawnerCommands, debrief: &Debrief) {
    let color = if debrief.won { WIN } else { ERROR_COLOR };
    parent
        .spawn((
            Node {
                width: percent(100),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(14)),
                row_gap: px(6),
                border: UiRect::all(px(2)),
                border_radius: BorderRadius::all(px(10)),
                ..default()
            },
            BackgroundColor(PANEL),
            BorderColor::all(color),
        ))
        .with_children(|card| {
            card.spawn((
                Text::new(debrief.title.clone()),
                TextFont::from_font_size(32.0),
                TextColor(color),
            ));
            for reason in &debrief.reasons {
                card.spawn((
                    Text::new(reason.clone()),
                    TextFont::from_font_size(18.0),
                    TextColor(TEXT_COLOR),
                ));
            }
            card.spawn((
                Text::new(debrief.facts.join("\n")),
                TextFont::from_font_size(15.0),
                TextColor(DIM_TEXT),
            ));
        });
}

/// A full-screen column with its content in the middle.
fn centred(parent: &mut ChildSpawnerCommands, content: impl FnOnce(&mut ChildSpawnerCommands)) {
    parent
        .spawn(Node {
            width: percent(100),
            height: percent(100),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            row_gap: px(12),
            ..default()
        })
        .with_children(content);
}

/// The status line and the session buttons.
fn spawn_top_bar(parent: &mut ChildSpawnerCommands, playing: &Playing) {
    parent
        .spawn(Node {
            align_items: AlignItems::Center,
            column_gap: px(8),
            ..default()
        })
        .with_children(|bar| {
            bar.spawn((
                StatusText,
                Text::new(status_line(playing)),
                TextFont::from_font_size(24.0),
                TextColor(TEXT_COLOR),
                Node {
                    flex_grow: 1.0,
                    ..default()
                },
            ));
            if playing.result.is_some() {
                return;
            }
            let small =
                |action: UiAction, text: &str| button_sized(action, text.to_owned(), Val::Auto);
            if playing.flight.can_switch() {
                bar.spawn(small(UiAction::SwitchPilot, "Switch pilot"));
            }
            let model = playing.flight.model();
            if playing.table.is_local() {
                let pause = if model.is_paused() { "Go on" } else { "Pause" };
                bar.spawn(small(UiAction::TogglePause, pause));
                bar.spawn(small(UiAction::Undo, "Take back"));
                bar.spawn(small(UiAction::Redo, "Play again"));
            } else if model.request(&playing.table).is_some() {
                bar.spawn(small(UiAction::Answer(true), "Agree"));
                bar.spawn(small(UiAction::Answer(false), "Refuse"));
            } else {
                let pause = if model.is_paused() {
                    (Ask::Resume, "Go on")
                } else {
                    (Ask::Pause, "Ask to pause")
                };
                bar.spawn(small(UiAction::Ask(Ask::Undo), "Ask to take back"));
                bar.spawn(small(UiAction::Redo, "Play again"));
                bar.spawn(small(UiAction::Ask(pause.0), pause.1));
                bar.spawn(small(UiAction::Ask(Ask::Stop), "Ask to save and stop"));
            }
            let view = if playing.drawn {
                "Text view (F2)"
            } else {
                "Drawn view (F2)"
            };
            bar.spawn(small(UiAction::ToggleDrawn, view));
            bar.spawn(small(UiAction::OpenMenu, "Menu (Esc)"));
        });
}

/// The cockpit as text, for now.
fn spawn_cockpit(parent: &mut ChildSpawnerCommands, playing: &Playing) {
    let lines = playing.flight.view().map_or_else(
        || vec!["Waiting for the game to start...".to_owned()],
        render::cockpit,
    );
    parent.spawn(panel()).with_children(|panel| {
        for line in lines {
            panel.spawn((
                Text::new(line),
                TextFont::from_font_size(17.0),
                TextColor(TEXT_COLOR),
            ));
        }
    });
}

/// The scene of the cockpit on screen (`None` before the game starts).
fn drawn_scene(playing: &Playing, art: &SkinArt) -> Option<Scene> {
    let view = playing.flight.view()?;
    // Choices only apply to the cockpit of the seat that acts.
    let choices = if playing.flight.acting() == Some(view.me) {
        playing.flight.choices()
    } else {
        Vec::new()
    };
    let input = Input {
        view,
        choices: &choices,
        steps: playing.flight.steps(),
        marked: &playing.marked,
    };
    Some(scene::build(input, &SkinLayout(&art.skin)))
}

/// The track openings above the code-drawn controls.
fn spawn_drawn(parent: &mut ChildSpawnerCommands, scene: &Scene, paint: Paint) {
    let has_main = scene.main.is_some();
    let frame_width = scene
        .main
        .as_ref()
        .map_or(TRACK_FRAME_WIDTH, |b| b.layout.width);
    let frame_height = scene
        .main
        .as_ref()
        .map_or(TRACK_FRAME_HEIGHT, |b| b.layout.height);
    let preview = scene.preview_height();
    let track_height = preview + frame_height + scene.track_tail_height();
    let bounds = scene.frame_bounds();
    let (left_padding, right_padding) = cockpit_balance(scene);
    parent
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: px(8),
            ..default()
        })
        .with_children(|column| {
            column
                .spawn(Node {
                    column_gap: px(10),
                    padding: UiRect {
                        left: px(left_padding),
                        right: px(right_padding),
                        ..default()
                    },
                    ..default()
                })
                .with_children(|row| {
                    if let Some(fuel) = scene.unplaced_module(Board::Fuel) {
                        row.spawn(Node {
                            margin: UiRect::top(px(preview)),
                            ..default()
                        })
                        .with_children(|area| spawn_board(area, fuel, paint));
                    }
                    row.spawn(Node {
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        row_gap: px(8),
                        ..default()
                    })
                    .with_children(|centre| {
                        centre
                            .spawn(Node {
                                width: px(frame_width),
                                height: px(track_height),
                                margin: UiRect {
                                    left: px((-bounds.x).max(0.0)),
                                    top: px((-bounds.y).max(0.0)),
                                    right: px((bounds.x + bounds.w - frame_width).max(0.0)),
                                    bottom: px((bounds.y + bounds.h - track_height).max(0.0)),
                                },
                                ..default()
                            })
                            .with_children(|tracks| {
                                tracks.spawn(super::artwork::track_layer()).with_children(
                                    |behind| {
                                        spawn_tracks(behind, scene, paint, track_height);
                                    },
                                );
                                spawn_track_frame(tracks, scene, paint);
                            });
                        if let Some(trainee) = scene.unplaced_module(Board::Trainee) {
                            centre
                                .spawn(Node {
                                    align_self: AlignSelf::Center,
                                    ..default()
                                })
                                .with_children(|area| spawn_board(area, trainee, paint));
                        }
                    });
                    spawn_right_modules(row, scene, paint);
                    row.spawn(Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: px(8),
                        ..default()
                    })
                    .with_children(|side| spawn_auxiliary_controls(side, scene, paint));
                });
            if !has_main {
                spawn_legacy_controls(column, scene, paint);
            }
        });
}

fn spawn_tracks(parent: &mut ChildSpawnerCommands, scene: &Scene, paint: Paint, height: f32) {
    for board in [&scene.route, &scene.descent] {
        let Some(((left, top), window)) = scene
            .track_position(board.layout.board)
            .zip(scene.track_window(board.layout.board))
        else {
            error!("Missing current-space anchor for {:?}", board.layout.board);
            continue;
        };
        parent
            .spawn(Node {
                position_type: PositionType::Absolute,
                left: px(window.x),
                width: px(window.w),
                height: px(height),
                ..default()
            })
            .with_children(|viewport| {
                let mut strip = viewport.spawn(Node {
                    position_type: PositionType::Absolute,
                    left: px(left - window.x),
                    top: px(top),
                    width: px(board.layout.width),
                    height: px(board.layout.height),
                    ..default()
                });
                if let Some(dy) = paint.changes.track(board.layout.board) {
                    let animation = Animate::new(Motion::Move { dx: 0.0, dy }, 0.0);
                    strip.insert((animation.start(), animation));
                }
                strip.with_children(|area| {
                    spawn_board_at_origin(area, board, paint);
                });
            });
    }
}

fn spawn_right_modules(parent: &mut ChildSpawnerCommands, scene: &Scene, paint: Paint) {
    if scene.unplaced_module(Board::Faults).is_some()
        || scene.unplaced_module(Board::Wind).is_some()
    {
        parent
            .spawn(Node {
                margin: UiRect::top(px(scene.preview_height())),
                flex_direction: FlexDirection::Column,
                row_gap: px(8),
                ..default()
            })
            .with_children(|area| {
                for kind in [Board::Wind, Board::Faults] {
                    if let Some(board) = scene.unplaced_module(kind) {
                        spawn_board(area, board, paint);
                    }
                }
            });
    }
}

fn spawn_track_frame(parent: &mut ChildSpawnerCommands, scene: &Scene, paint: Paint) {
    parent
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                top: px(scene.preview_height()),
                width: px(scene
                    .main
                    .as_ref()
                    .map_or(TRACK_FRAME_WIDTH, |b| b.layout.width)),
                height: px(scene
                    .main
                    .as_ref()
                    .map_or(TRACK_FRAME_HEIGHT, |b| b.layout.height)),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|frame| {
            if let Some(main) = &scene.main {
                spawn_board_at_origin(frame, main, paint);
                for module in &scene.module_boards {
                    let Some(origin) = scene.module_origin(module.layout.board) else {
                        continue;
                    };
                    frame
                        .spawn(Node {
                            position_type: PositionType::Absolute,
                            left: px(origin.x),
                            top: px(origin.y),
                            ..default()
                        })
                        .with_children(|area| {
                            spawn_board_at_origin(area, module, paint);
                        });
                }
            } else {
                spawn_board_at_origin(frame, &scene.track_frame, paint);
            }
        });
}

fn spawn_auxiliary_controls(parent: &mut ChildSpawnerCommands, scene: &Scene, paint: Paint) {
    if scene.main.is_some() {
        spawn_board(parent, &scene.hand, paint);
        if scene.panel.elements.len() > 1 {
            spawn_board(parent, &scene.panel, paint);
        }
        parent.spawn(note(scene.main_tokens.clone()));
        for element in &scene.instruments.elements {
            if element.art == ArtKey::Readout {
                parent.spawn(note(element.label.clone()));
            }
        }
    }
}

fn spawn_legacy_controls(parent: &mut ChildSpawnerCommands, scene: &Scene, paint: Paint) {
    parent
        .spawn(Node {
            column_gap: px(10),
            ..default()
        })
        .with_children(|row| {
            spawn_board(row, &scene.panel, paint);
            row.spawn(Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(8),
                ..default()
            })
            .with_children(|instruments| {
                spawn_board(instruments, &scene.instruments, paint);
                spawn_board(instruments, &scene.hand, paint);
            });
        });
}

/// The latest `shown` narration lines.
fn spawn_log(parent: &mut ChildSpawnerCommands, log: &[Line], shown: usize) {
    parent.spawn(panel()).with_children(|panel| {
        let start = log.len().saturating_sub(shown);
        for line in log.iter().skip(start) {
            let (text, color) = match line {
                Line::Event(text) => (text.clone(), DIM_TEXT),
                Line::Rejected(text) => (format!("! {text}"), ERROR_COLOR),
                Line::Notice(text) => (format!("* {text}"), ACCENT),
                Line::Request(text) => (format!("* {text} (Agree or Refuse above)"), ACCENT),
            };
            panel.spawn((
                Text::new(text),
                TextFont::from_font_size(15.0),
                TextColor(color),
            ));
        }
    });
}

/// Beside the drawn cockpit: the current legal choices and a way back.
fn spawn_actions(parent: &mut ChildSpawnerCommands, playing: &Playing, scene: &Scene) {
    if let Some((seat, danger)) = playing.flight.acting().zip(playing.flight.warning()) {
        spawn_warning(parent, seat, &danger.to_string());
        return;
    }
    let choices = playing.flight.choices();
    let Some(seat) = playing.flight.acting().filter(|_| !choices.is_empty()) else {
        parent.spawn(note(status_line(playing)));
        parent.spawn(hint_line(String::new()));
        return;
    };
    parent.spawn(heading(format!("{seat}, your choice"), 24.0));
    let guide = if playing.choosing_focus {
        "Choose a Focus adjustment, or go back.".to_owned()
    } else {
        scene.guide.clone()
    };
    parent.spawn(hint_line(guide));
    let visible = drawn_choices(&choices, playing.choosing_focus);
    if visible.len() > 8 {
        parent.spawn(note("Scroll over the choices to see more.".to_owned()));
    }
    parent
        .spawn((
            ChoiceScroll,
            ScrollPosition::default(),
            Node {
                width: percent(100),
                max_height: px(300),
                flex_shrink: 0.0,
                overflow: Overflow::scroll_y(),
                ..default()
            },
        ))
        .with_children(|list| {
            list.spawn(choice_grid()).with_children(|grid| {
                for (number, (action, label)) in visible.into_iter().enumerate() {
                    let label = if number < 9 {
                        format!("{}. {label}", number + 1)
                    } else {
                        label
                    };
                    grid.spawn(button_sized(action, label, px(CHOICE_WIDTH)));
                }
            });
        });
    if choices
        .iter()
        .any(|choice| matches!(choice.step(), Step::Reroll(_)))
    {
        for prompt in &scene.prompts {
            if let scene::Click::Pick(index) = prompt.click {
                parent.spawn(button_sized(
                    UiAction::Pick(index),
                    prompt.label.clone(),
                    px(CHOICE_WIDTH),
                ));
            }
        }
    }
    if playing.choosing_focus || !playing.flight.steps().is_empty() {
        parent.spawn(button_sized(
            UiAction::StepBack,
            "Back a step (Backspace)".to_owned(),
            px(CHOICE_WIDTH),
        ));
    }
}

pub(super) fn drawn_choices(
    choices: &[Choice<Step, Action>],
    choosing_focus: bool,
) -> Vec<(UiAction, String)> {
    let mut result = Vec::new();
    let mut offered_focus = false;
    for (index, choice) in choices.iter().enumerate() {
        match choice.step() {
            Step::Focus(value) if *value != 0 && !choosing_focus => {
                if !offered_focus {
                    result.push((UiAction::SelectFocus, "Use Focus".to_owned()));
                    offered_focus = true;
                }
            }
            Step::Focus(value) if *value != 0 || !choosing_focus => {
                result.push((UiAction::Pick(index), choice.step().to_string()));
            }
            Step::Focus(_) => {}
            _ if !choosing_focus => {
                result.push((UiAction::Pick(index), choice.step().to_string()));
            }
            _ => {}
        }
    }
    result
}

/// The move just chosen would lose (or leave a control short of dice): do it anyway, or go
/// back. Enter does not confirm, so a stray key cannot.
fn spawn_warning(parent: &mut ChildSpawnerCommands, seat: glide_path_rules::Seat, danger: &str) {
    parent.spawn(heading(format!("{seat}, are you sure?"), 24.0));
    parent.spawn((
        Text::new(capitalized(danger)),
        TextFont::from_font_size(18.0),
        TextColor(ERROR_COLOR),
        TextLayout::justify(Justify::Center),
        Node {
            width: percent(100),
            min_height: px(44),
            ..default()
        },
    ));
    parent.spawn(choice_grid()).with_children(|grid| {
        grid.spawn(button_sized(
            UiAction::StepBack,
            "Back (Backspace)".to_owned(),
            px(CHOICE_WIDTH),
        ));
        grid.spawn(button_sized(
            UiAction::Confirm,
            "Do it anyway".to_owned(),
            px(CHOICE_WIDTH),
        ));
    });
}

/// `text` with a capital first letter.
fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// The hint line (see `show_hint`), showing `guide` until the pointer is on something.
fn hint_line(guide: String) -> impl Bundle {
    (
        Text::new(guide.clone()),
        TextFont::from_font_size(17.0),
        TextColor(ACCENT),
        TextLayout::justify(Justify::Center),
        Node {
            width: percent(100),
            min_height: px(44),
            ..default()
        },
        HintText { guide },
    )
}

/// A wrapping row of choice-sized buttons.
fn choice_grid() -> Node {
    Node {
        width: px(SIDE_WIDTH),
        flex_wrap: FlexWrap::Wrap,
        justify_content: JustifyContent::Center,
        column_gap: px(8),
        row_gap: px(8),
        ..default()
    }
}

/// A button per choice, numbered for the keys 1 to 9.
fn spawn_choice_buttons(grid: &mut ChildSpawnerCommands, playing: &Playing) {
    for (index, choice) in playing.flight.choices().iter().enumerate() {
        let label = if index < 9 {
            format!("{}. {}", index + 1, choice.step())
        } else {
            choice.step().to_string()
        };
        grid.spawn(button_sized(UiAction::Pick(index), label, px(CHOICE_WIDTH)));
    }
}

/// The acting seat's options for the next step, the steps so far, and a way back.
fn spawn_choices(parent: &mut ChildSpawnerCommands, playing: &Playing) {
    let choices = playing.flight.choices();
    let Some(seat) = playing.flight.acting().filter(|_| !choices.is_empty()) else {
        parent.spawn(note(status_line(playing)));
        return;
    };
    parent.spawn(heading(format!("{seat}, your choice"), 24.0));
    let steps = playing.flight.steps();
    if !steps.is_empty() {
        let so_far: Vec<String> = steps.iter().map(ToString::to_string).collect();
        parent.spawn(note(so_far.join("  >  ")));
    }
    parent.spawn(choice_grid()).with_children(|grid| {
        spawn_choice_buttons(grid, playing);
    });
    if !steps.is_empty() {
        parent.spawn(button_sized(
            UiAction::StepBack,
            "Back a step (Backspace)".to_owned(),
            px(CHOICE_WIDTH),
        ));
    }
}

/// A dark rounded box holding lines of text.
fn panel() -> impl Bundle {
    (
        Node {
            width: percent(100),
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(px(12)),
            row_gap: px(4),
            border_radius: BorderRadius::all(px(8)),
            ..default()
        },
        BackgroundColor(PANEL),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use glide_path_rules::{Catalogue, GlidePath, Seat};
    use tabletop_core::Engine;

    #[test]
    fn focus_choice_is_grouped_without_losing_legal_indices() {
        let choices = [
            Choice::More(Step::Focus(-2)),
            Choice::More(Step::Focus(-1)),
            Choice::More(Step::Focus(0)),
            Choice::More(Step::Focus(1)),
        ];
        let initial = drawn_choices(&choices, false);
        assert_eq!(
            initial
                .iter()
                .map(|(action, _)| *action)
                .collect::<Vec<_>>(),
            [UiAction::SelectFocus, UiAction::Pick(2)]
        );
        let adjustments = drawn_choices(&choices, true);
        assert_eq!(
            adjustments
                .iter()
                .map(|(action, _)| *action)
                .collect::<Vec<_>>(),
            [UiAction::Pick(0), UiAction::Pick(1), UiAction::Pick(3)]
        );
        let no_adjustment = [Choice::More(Step::Focus(0))];
        assert_eq!(
            drawn_choices(&no_adjustment, false)
                .first()
                .map(|item| item.0),
            Some(UiAction::Pick(0))
        );
    }

    #[test]
    fn design_size_accounts_for_large_custom_board_and_track_preview() -> Result<(), String> {
        let text = include_str!("../../../tests/fixtures/board-geometry.ron");
        let mut skin = crate::ui::skin::Skin::parse(text)?;
        skin.component_sizes.push((
            crate::ui::skin::ComponentKind::Board(Board::Main),
            (4856.0, 6800.0),
        ));
        skin.art = crate::ui::skin::fixture_skin()?.art;
        let scenario = Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
            .map_err(|e| e.to_string())?
            .scenario("S00")
            .map_err(|e| e.to_string())?;
        let view = Engine::<GlidePath>::new(scenario, 3)
            .map_err(|e| e.to_string())?
            .0
            .view(Seat::Captain);
        let scene = scene::build(
            Input {
                view: &view,
                choices: &[],
                steps: &[],
                marked: &[],
            },
            &SkinLayout(&skin),
        );
        let board = scene.main.as_ref().ok_or("main")?;
        let (left_padding, right_padding) = cockpit_balance(&scene);
        assert_eq!(right_padding, 0.0);
        assert_eq!(
            left_padding,
            scene.hand.bounds().w.max(scene.panel.bounds().w) + 10.0
        );
        let design = scene_design_size(&scene);
        assert!(design.x >= board.layout.width + SIDE_WIDTH);
        assert!(design.y >= board.layout.height + scene.preview_height());
        Ok(())
    }
}
