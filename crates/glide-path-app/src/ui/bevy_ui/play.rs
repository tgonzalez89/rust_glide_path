//! The game screen: the drawn cockpit (or the text one), what to do now with buttons for the
//! steps that have no spot on the boards, and the narration. The list of every choice stays as
//! a fallback: folded away beside the drawn cockpit, always shown beside the text one.

use bevy::prelude::*;
use bevy::text::TextReadWriteMode;
use tabletop_menu::Menu;
use tabletop_session::Ask;

use super::animate::Animate;
use super::draw::{Paint, SkinArt, spawn_board};
use super::screens::spawn_menu_items;
use super::state::{HintText, Overlay, Playing, SaveName, StatusText, UiAction};
use super::widgets::{button, button_sized, heading, note, text_box};
use super::{ACCENT, DIM_TEXT, ERROR_COLOR, PANEL, TEXT_COLOR};
use crate::flight::Line;
use crate::menu::GpMenu;
use crate::ui::art::{ArtKey, Board};
use crate::ui::cli::render;
use crate::ui::layout::{
    MAIN_HEIGHT, TRACK_DESCENT_X, TRACK_FRAME_HEIGHT, TRACK_FRAME_WIDTH, TRACK_PREVIEW_HEIGHT,
    TRACK_ROUTE_X, track_left,
};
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
                            column_gap: px(16),
                            ..default()
                        })
                        .with_children(|main| {
                            // A zero basis lets the column shrink and its lines wrap.
                            main.spawn(Node {
                                flex_grow: 1.0,
                                flex_basis: px(0),
                                min_width: px(0),
                                flex_direction: FlexDirection::Column,
                                row_gap: px(12),
                                ..default()
                            })
                            .with_children(|left| {
                                if let Some(scene) = scene {
                                    spawn_drawn(left, scene, paint);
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
        .spawn(Node {
            width: px(SIDE_WIDTH),
            flex_shrink: 0.0,
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: px(8),
            overflow: Overflow::clip(),
            ..default()
        })
        .with_children(|side| {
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
    parent
        .spawn(Node {
            flex_direction: FlexDirection::Column,
            row_gap: px(8),
            ..default()
        })
        .with_children(|column| {
            column
                .spawn(Node {
                    column_gap: px(10),
                    ..default()
                })
                .with_children(|row| {
                    if let Some(fuel) = scene.module_board(Board::Fuel) {
                        row.spawn(Node {
                            margin: UiRect::top(px(TRACK_PREVIEW_HEIGHT)),
                            ..default()
                        })
                        .with_children(|area| spawn_board(area, fuel, paint));
                    }
                    row.spawn(Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: px(8),
                        ..default()
                    })
                    .with_children(|centre| {
                        centre
                            .spawn(Node {
                                width: px(TRACK_FRAME_WIDTH),
                                height: px(TRACK_PREVIEW_HEIGHT
                                    + if has_main {
                                        MAIN_HEIGHT
                                    } else {
                                        TRACK_FRAME_HEIGHT
                                    }),
                                overflow: Overflow::clip(),
                                ..default()
                            })
                            .with_children(|tracks| {
                                for (board, window_x) in [
                                    (&scene.route, TRACK_ROUTE_X),
                                    (&scene.descent, TRACK_DESCENT_X),
                                ] {
                                    let Some(top) = scene.track_top(board.layout.board) else {
                                        error!(
                                            "Missing current-space anchor for {:?}",
                                            board.layout.board
                                        );
                                        continue;
                                    };
                                    let mut strip = tracks.spawn(Node {
                                        position_type: PositionType::Absolute,
                                        left: px(track_left(window_x)),
                                        top: px(top),
                                        width: px(board.layout.width),
                                        height: px(board.layout.height),
                                        ..default()
                                    });
                                    if let Some(dy) = paint.changes.track(board.layout.board) {
                                        let animation =
                                            Animate::new(Motion::Move { dx: 0.0, dy }, 0.0);
                                        strip.insert((animation.start(), animation));
                                    }
                                    strip.with_children(|area| spawn_board(area, board, paint));
                                }
                                spawn_track_frame(tracks, scene, paint);
                            });
                        if let Some(trainee) = scene.module_board(Board::Trainee) {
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
                    .with_children(|side| spawn_overview(side, scene, paint));
                });
            if !has_main {
                spawn_legacy_controls(column, scene, paint);
            }
        });
}

fn spawn_right_modules(parent: &mut ChildSpawnerCommands, scene: &Scene, paint: Paint) {
    if scene.module_board(Board::Faults).is_some() || scene.module_board(Board::Wind).is_some() {
        parent
            .spawn(Node {
                margin: UiRect::top(px(TRACK_PREVIEW_HEIGHT)),
                flex_direction: FlexDirection::Column,
                row_gap: px(8),
                ..default()
            })
            .with_children(|area| {
                for kind in [Board::Wind, Board::Faults] {
                    if let Some(board) = scene.module_board(kind) {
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
                top: px(TRACK_PREVIEW_HEIGHT),
                width: px(TRACK_FRAME_WIDTH),
                height: px(if scene.main.is_some() {
                    MAIN_HEIGHT
                } else {
                    TRACK_FRAME_HEIGHT
                }),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|frame| {
            if let Some(main) = &scene.main {
                spawn_board(frame, main, paint);
                if let Some(icy) = scene.module_board(Board::Icy) {
                    frame
                        .spawn(Node {
                            position_type: PositionType::Absolute,
                            left: px(82.0),
                            top: px(408.0),
                            ..default()
                        })
                        .with_children(|area| {
                            spawn_board(area, icy, paint);
                        });
                }
            } else {
                spawn_board(frame, &scene.track_frame, paint);
            }
        });
}

fn spawn_overview(parent: &mut ChildSpawnerCommands, scene: &Scene, paint: Paint) {
    spawn_board(parent, &scene.route_overview, paint);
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

/// Beside the drawn cockpit: what to do now (or what is under the pointer), buttons for the
/// steps with no spot on the boards, a way back, and the folded list of every choice.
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
    parent.spawn(hint_line(scene.guide.clone()));
    parent.spawn(choice_grid()).with_children(|grid| {
        for prompt in &scene.prompts {
            let action = match prompt.click {
                scene::Click::Pick(index) => UiAction::Pick(index),
                scene::Click::Mark(die) => UiAction::Mark(die),
            };
            grid.spawn(button_sized(action, prompt.label.clone(), px(CHOICE_WIDTH)));
        }
        if !playing.flight.steps().is_empty() {
            grid.spawn(button_sized(
                UiAction::StepBack,
                "Back a step (Backspace)".to_owned(),
                px(CHOICE_WIDTH),
            ));
        }
        let list = if playing.show_list {
            "Hide the list".to_owned()
        } else {
            format!("All choices ({})", choices.len())
        };
        grid.spawn(button_sized(UiAction::ToggleList, list, px(CHOICE_WIDTH)));
    });
    if playing.show_list {
        parent.spawn(choice_grid()).with_children(|grid| {
            spawn_choice_buttons(grid, playing);
        });
    }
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
