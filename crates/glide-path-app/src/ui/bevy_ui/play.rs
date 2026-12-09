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
use crate::ui::art::{Anchor, ArtKey, Board};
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
const SIDE_WIDTH: f32 = 456.0;
/// Width of a choice button (two per row).
const CHOICE_WIDTH: f32 = 224.0;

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
pub(super) struct BoardViewport {
    pub(super) center_offset: f32,
}

#[derive(Component)]
pub(super) struct BoardContent;

#[derive(Component)]
pub(super) struct BoardScale(pub(super) f32);

#[derive(Component)]
struct CockpitFrame;

#[derive(Component)]
pub(super) struct SideScroll;

#[derive(Component)]
pub(super) struct AbilityScroll;

#[derive(Component)]
pub(super) struct ChoiceScroll;

#[derive(Default)]
pub(super) struct PanelScrolls {
    pub(super) side: Vec2,
    pub(super) abilities: Vec2,
}

#[derive(Component)]
struct HandDisplay;

#[derive(Component)]
struct ReadoutDisplay;

fn side_width(scene: &Scene) -> f32 {
    SIDE_WIDTH
        .max(split_modules(scene).0.map_or(0.0, |board| board.bounds().w))
        .max(scene.hand.bounds().w)
}

fn split_modules(scene: &Scene) -> (Option<scene::BoardScene>, Option<scene::BoardScene>) {
    let source = &scene.modules;
    let mut modules = source.clone();
    let mut cards = source.clone();
    let is_card = |anchor| {
        matches!(
            anchor,
            Anchor::Card(_)
                | Anchor::CardTitle(_)
                | Anchor::CardDescription(_)
                | Anchor::CardDie(..)
        )
    };
    modules.elements.retain(|element| !is_card(element.at));
    modules.layout.retain_anchors(|anchor| !is_card(anchor));
    let Some(first) = source.layout.get(Anchor::Card(0)) else {
        return ((modules.elements.len() > 1).then_some(modules), None);
    };
    modules.layout.height = (first.y - 8.0).max(0.0);
    modules.layout.replace(
        Anchor::Board,
        crate::ui::layout::Rect::new(0.0, 0.0, modules.layout.width, modules.layout.height),
    );
    cards.elements.retain(|element| is_card(element.at));
    cards.layout.retain_anchors(is_card);
    let mut count = 0;
    let mut top = 0.0;
    while let Some(rect) = source.layout.get(Anchor::Card(count)) {
        let x = -rect.x;
        let y = top - rect.y;
        for anchor in [
            Anchor::Card(count),
            Anchor::CardTitle(count),
            Anchor::CardDescription(count),
            Anchor::CardDie(count, glide_path_rules::Seat::Captain),
            Anchor::CardDie(count, glide_path_rules::Seat::FirstOfficer),
        ] {
            if let Some(mut item) = source.layout.get(anchor) {
                item.x += x;
                item.y += y;
                cards.layout.replace(anchor, item);
            }
        }
        top += rect.h + 8.0;
        count += 1;
    }
    cards.layout.width = first.w;
    cards.layout.height = top - 8.0;
    cards.layout.replace(
        Anchor::Board,
        crate::ui::layout::Rect::new(0.0, 0.0, cards.layout.width, cards.layout.height),
    );
    ((modules.elements.len() > 1).then_some(modules), Some(cards))
}

fn cockpit_balance(scene: &Scene) -> (f32, f32) {
    let bounds = scene.frame_bounds();
    let frame_width = scene
        .main
        .as_ref()
        .map_or(TRACK_FRAME_WIDTH, |board| board.layout.width);
    let left = scene
        .unplaced_module(Board::Fuel)
        .map_or(0.0, |board| board.bounds().w + 10.0)
        + (-bounds.x).max(0.0);
    let right_modules = [Board::Wind, Board::Faults]
        .into_iter()
        .filter_map(|board| scene.unplaced_module(board))
        .map(|board| board.bounds().w)
        .fold(0.0, f32::max);
    let auxiliary = if scene.main.is_some() && scene.panel.elements.len() > 1 {
        scene.panel.bounds().w
    } else {
        0.0
    };
    let right = auxiliary
        + (bounds.x + bounds.w - frame_width).max(0.0)
        + if auxiliary > 0.0 { 10.0 } else { 0.0 }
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
    scrolls: &PanelScrolls,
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
                    min_height: px(0),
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
                            spawn_side(main, playing, menu, scene, paint, scrolls.side);
                        });
                    if let Some(scene) = scene {
                        spawn_abilities(screen, scene, paint, scrolls.abilities);
                    }
                });
        }
    }
}

fn spawn_abilities(parent: &mut ChildSpawnerCommands, scene: &Scene, paint: Paint, scroll: Vec2) {
    let Some(cards) = split_modules(scene).1 else {
        return;
    };
    let mut changes = Changes::default();
    for (index, element) in cards.elements.iter().enumerate() {
        if let Some(original) = scene
            .modules
            .elements
            .iter()
            .position(|item| item == element)
            && let Some(motion) = paint.changes.of(Board::Modules, original)
        {
            changes.arrive.push((Board::Modules, index, motion));
        }
    }
    let card_paint = Paint {
        changes: &changes,
        ..paint
    };
    parent
        .spawn((
            AbilityScroll,
            ScrollPosition(scroll),
            Node {
                position_type: PositionType::Absolute,
                left: px(16),
                top: px(80),
                bottom: px(16),
                width: px(cards.layout.width),
                overflow: Overflow::scroll_y(),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|panel| spawn_board(panel, &cards, card_paint));
}

fn spawn_board_view(
    parent: &mut ChildSpawnerCommands,
    view: BoardView,
    scene: &Scene,
    paint: Paint,
) {
    let centering_margin = side_width(scene) + 16.0;
    parent
        .spawn((
            BoardViewport {
                center_offset: centering_margin / 2.0,
            },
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
                    BoardScale(1.0),
                    Node {
                        position_type: PositionType::Absolute,
                        left: percent(50),
                        top: percent(50),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    UiTransform {
                        translation: Val2::px(view.pan.x, view.pan.y),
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
    scroll: Vec2,
) {
    parent
        .spawn((
            SideScroll,
            ScrollPosition(scroll),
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
            if playing.result.is_none() {
                side.spawn((
                    StatusText,
                    Text::new(status_line(playing)),
                    TextFont::from_font_size(26.0),
                    TextColor(TEXT_COLOR),
                ));
            }
            if let Some(scene) = scene {
                side.spawn((
                    HandDisplay,
                    Node {
                        flex_shrink: 0.0,
                        ..default()
                    },
                ))
                .with_children(|hand| spawn_board(hand, &scene.hand, paint));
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
                if let Some(modules) = split_modules(scene).0 {
                    spawn_board(side, &modules, paint);
                }
                side.spawn((
                    ReadoutDisplay,
                    Node {
                        flex_direction: FlexDirection::Column,
                        flex_shrink: 0.0,
                        ..default()
                    },
                ))
                .with_children(|readouts| {
                    readouts.spawn((
                        Text::new(scene.main_tokens.clone()),
                        TextFont::from_font_size(23.0),
                        TextColor(DIM_TEXT),
                    ));
                    for element in &scene.instruments.elements {
                        if element.art == ArtKey::Readout {
                            readouts.spawn((
                                Text::new(element.label.clone()),
                                TextFont::from_font_size(23.0),
                                TextColor(DIM_TEXT),
                            ));
                        }
                    }
                });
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

/// The session buttons.
fn spawn_top_bar(parent: &mut ChildSpawnerCommands, playing: &Playing) {
    parent
        .spawn(Node {
            align_items: AlignItems::Center,
            column_gap: px(8),
            ..default()
        })
        .with_children(|bar| {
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
            if playing.drawn {
                bar.spawn(small(UiAction::ResetBoard, "Reset board view"));
            }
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
                TextFont::from_font_size(19.0),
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
                    if scene.main.is_some() && scene.panel.elements.len() > 1 {
                        spawn_board(row, &scene.panel, paint);
                    }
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
            CockpitFrame,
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
                TextFont::from_font_size(22.0),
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
    let Some(_seat) = playing.flight.acting().filter(|_| !choices.is_empty()) else {
        parent.spawn(hint_line(String::new()));
        return;
    };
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
        TextFont::from_font_size(20.0),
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
        TextFont::from_font_size(19.0),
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
    let Some(_seat) = playing.flight.acting().filter(|_| !choices.is_empty()) else {
        return;
    };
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
            flex_shrink: 0.0,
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
    use crate::menu::GameKind;
    use crate::ui::bevy_ui::state::{Phase, State};
    use glide_path_rules::{Catalogue, GlidePath, Seat};
    use tabletop_core::Engine;

    fn within(world: &World, mut entity: Entity, ancestor: Entity) -> bool {
        while let Some(parent) = world.get::<ChildOf>(entity) {
            entity = parent.parent();
            if entity == ancestor {
                return true;
            }
        }
        false
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "The test checks the fixed panel and its contents in one hierarchy"
    )]
    fn dice_and_readouts_are_outside_the_zoomed_board_and_reset_is_in_the_top_bar()
    -> Result<(), String> {
        let table = crate::setup::tests::two_people(41)?;
        let mut state = State::new(GpMenu::new_menu());
        state.start_playing(table, GameKind::Local);
        let Phase::Playing(playing) = &state.phase else {
            return Err("game".into());
        };
        let scenario = Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
            .map_err(|error| error.to_string())?
            .scenario("S00")
            .map_err(|error| error.to_string())?;
        let mut view = Engine::<GlidePath>::new(scenario, 3)
            .map_err(|error| error.to_string())?
            .0
            .view(Seat::Captain);
        view.abilities.in_play = vec![glide_path_rules::AbilityId::WorkingTogether];
        let scene = scene::build(
            Input {
                view: &view,
                choices: &[],
                steps: &[],
                marked: &[],
            },
            &crate::ui::layout::CodeLayout,
        );
        let art = SkinArt::new(
            crate::ui::skin::Skin::default(),
            std::path::Path::new(""),
            &mut Assets::<Image>::default(),
        );
        let changes = Changes::default();
        let paint = Paint {
            art: &art,
            anchors: false,
            changes: &changes,
        };
        let mut world = World::new();
        let root = world.spawn(Node::default()).id();
        let mut queue = bevy::ecs::world::CommandQueue::default();
        Commands::new(&mut queue, &world)
            .entity(root)
            .with_children(|parent| {
                spawn_playing(
                    parent,
                    playing,
                    &state.menu,
                    paint,
                    Some(&scene),
                    &PanelScrolls::default(),
                );
            });
        queue.apply(&mut world);
        let board = world
            .query_filtered::<Entity, With<BoardContent>>()
            .single(&world)
            .map_err(|error| error.to_string())?;
        let viewport = world
            .query::<&BoardViewport>()
            .single(&world)
            .map_err(|error| error.to_string())?;
        assert_eq!(viewport.center_offset, side_width(&scene).midpoint(16.0));
        assert_eq!(
            world.get::<Node>(board).ok_or("board node")?.left,
            percent(50)
        );
        let side = world
            .query_filtered::<Entity, With<SideScroll>>()
            .single(&world)
            .map_err(|error| error.to_string())?;
        for entity in [
            world
                .query_filtered::<Entity, With<HandDisplay>>()
                .single(&world)
                .map_err(|error| error.to_string())?,
            world
                .query_filtered::<Entity, With<ReadoutDisplay>>()
                .single(&world)
                .map_err(|error| error.to_string())?,
        ] {
            assert!(within(&world, entity, side));
            assert!(!within(&world, entity, board));
        }
        let (reset, _) = world
            .query::<(Entity, &UiAction)>()
            .iter(&world)
            .find(|(_, action)| **action == UiAction::ResetBoard)
            .ok_or("reset")?;
        assert!(!within(&world, reset, board));
        assert!(!within(&world, reset, side));
        let status = world
            .query_filtered::<Entity, With<StatusText>>()
            .single(&world)
            .map_err(|error| error.to_string())?;
        assert!(within(&world, status, side));
        let readouts = world
            .query_filtered::<Entity, With<ReadoutDisplay>>()
            .single(&world)
            .map_err(|error| error.to_string())?;
        let (card, _) = world
            .query::<(Entity, &Text)>()
            .iter(&world)
            .find(|(_, text)| text.0 == "WORKING TOGETHER")
            .ok_or("card title")?;
        let abilities = world
            .query_filtered::<Entity, With<AbilityScroll>>()
            .single(&world)
            .map_err(|error| error.to_string())?;
        assert!(within(&world, card, abilities));
        assert!(!within(&world, card, board));
        assert!(!within(&world, card, side));
        assert_eq!(
            world
                .get::<Node>(abilities)
                .ok_or("ability panel")?
                .overflow,
            Overflow::scroll_y()
        );
        assert_eq!(
            world
                .get::<BackgroundColor>(abilities)
                .ok_or("background")?
                .0
                .alpha(),
            0.0
        );
        let children = world.get::<Children>(side).ok_or("side children")?;
        let readout_index = children
            .iter()
            .position(|entity| entity == readouts)
            .ok_or("readouts")?;
        assert!(readout_index < children.len() - 1);
        state.leave_game();
        Ok(())
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "The test sets up Bevy's headless UI layout"
    )]
    fn board_is_centered_in_the_window_without_covering_the_side_panel() -> Result<(), String> {
        use bevy::app::{HierarchyPropagatePlugin, PropagateSet, TaskPoolPlugin};
        use bevy::camera::{ComputedCameraValues, RenderTargetInfo, Viewport};
        use bevy::text::{FontCx, RemSize, ScaleCx, TextPipeline};
        use bevy::ui::{
            ComputedUiRenderTargetInfo, ComputedUiTargetCamera, sync_font_size_to_em_size,
            ui_layout_system, ui_surface::UiSurface, update::propagate_ui_target_cameras,
        };
        let table = crate::setup::tests::two_people(42)?;
        let mut state = State::new(GpMenu::new_menu());
        state.start_playing(table, GameKind::Local);
        let Phase::Playing(playing) = &state.phase else {
            return Err("game".into());
        };
        let scenario = Catalogue::load_official(concat!(env!("CARGO_MANIFEST_DIR"), "/../../data"))
            .map_err(|error| error.to_string())?
            .scenario("S00")
            .map_err(|error| error.to_string())?;
        let mut view = Engine::<GlidePath>::new(scenario, 3)
            .map_err(|error| error.to_string())?
            .0
            .view(Seat::Captain);
        view.abilities.in_play = vec![glide_path_rules::AbilityId::WorkingTogether];
        let mut scene = scene::build(
            Input {
                view: &view,
                choices: &[],
                steps: &[],
                marked: &[],
            },
            &crate::ui::layout::CodeLayout,
        );
        scene.track_frame.layout.put(
            Anchor::Axis,
            crate::ui::layout::Rect::new(-100.0, 0.0, 20.0, 20.0),
        );
        scene.track_frame.elements.push(scene::Element {
            art: ArtKey::Focus,
            label: String::new(),
            look: scene::Look::Idle,
            at: Anchor::Axis,
            click: None,
            turn: 0.0,
            scale: 1.0,
            size: None,
            hint: String::new(),
        });
        let design = super::super::animate::DESIGN_SIZE;
        let art = SkinArt::new(
            crate::ui::skin::Skin::default(),
            std::path::Path::new(""),
            &mut Assets::<Image>::default(),
        );
        let changes = Changes::default();
        let mut app = App::new();
        app.add_plugins((
            TaskPoolPlugin::default(),
            HierarchyPropagatePlugin::<ComputedUiTargetCamera>::new(PostUpdate),
            HierarchyPropagatePlugin::<ComputedUiRenderTargetInfo>::new(PostUpdate),
        ))
        .init_resource::<UiScale>()
        .init_resource::<UiSurface>()
        .init_resource::<TextPipeline>()
        .init_resource::<FontCx>()
        .init_resource::<RemSize>()
        .init_resource::<ScaleCx>()
        .add_systems(
            PostUpdate,
            (
                ApplyDeferred,
                propagate_ui_target_cameras,
                sync_font_size_to_em_size,
                ui_layout_system,
            )
                .chain(),
        )
        .configure_sets(
            PostUpdate,
            PropagateSet::<ComputedUiTargetCamera>::default()
                .after(propagate_ui_target_cameras)
                .before(ui_layout_system),
        )
        .configure_sets(
            PostUpdate,
            PropagateSet::<ComputedUiRenderTargetInfo>::default()
                .after(propagate_ui_target_cameras)
                .before(ui_layout_system),
        );
        let target = design.ceil().as_uvec2();
        let camera = app
            .world_mut()
            .spawn((
                Camera2d,
                Camera {
                    computed: ComputedCameraValues {
                        target_info: Some(RenderTargetInfo {
                            physical_size: target,
                            scale_factor: 1.0,
                        }),
                        ..default()
                    },
                    viewport: Some(Viewport {
                        physical_size: target,
                        ..default()
                    }),
                    ..default()
                },
            ))
            .id();
        let root = app
            .world_mut()
            .spawn(Node {
                width: percent(100),
                height: percent(100),
                min_height: px(0),
                ..default()
            })
            .id();
        let mut queue = bevy::ecs::world::CommandQueue::default();
        Commands::new(&mut queue, app.world())
            .entity(root)
            .with_children(|parent| {
                spawn_playing(
                    parent,
                    playing,
                    &state.menu,
                    Paint {
                        art: &art,
                        anchors: false,
                        changes: &changes,
                    },
                    Some(&scene),
                    &PanelScrolls::default(),
                );
            });
        queue.apply(app.world_mut());
        app.insert_resource(super::super::state::Shared(std::sync::Mutex::new(state)))
            .add_systems(Update, super::super::board_view::apply_board_view);
        for _ in 0..5 {
            app.update();
        }
        let world = app.world_mut();
        let (board, board_transform, view) = world
            .query_filtered::<(&ComputedNode, &UiGlobalTransform, &UiTransform), With<BoardContent>>()
            .single(world)
            .map_err(|error| error.to_string())?;
        let board_center = board_transform.affine().translation.x;
        let board_right = board_center + board.size().x * view.scale.x / 2.0;
        let (side, side_transform) = world
            .query_filtered::<(&ComputedNode, &UiGlobalTransform), With<SideScroll>>()
            .single(world)
            .map_err(|error| error.to_string())?;
        let side_left = side_transform.affine().translation.x - side.size().x / 2.0;
        assert!(
            (board_center - design.x.ceil() / 2.0).abs() <= 1.0,
            "board center {board_center}, target {}",
            design.x / 2.0
        );
        assert!(board_right <= side_left);
        let frame = world
            .query_filtered::<&UiGlobalTransform, With<CockpitFrame>>()
            .single(world)
            .map_err(|error| error.to_string())?;
        assert!(
            (frame.affine().translation.x - design.x.ceil() / 2.0).abs() <= 1.0,
            "frame {}, target {}, bounds {:?}, padding {:?}",
            frame.affine().translation.x,
            design.x.ceil() / 2.0,
            scene.frame_bounds(),
            cockpit_balance(&scene)
        );
        let target = UVec2::new(1280, 800);
        {
            let mut camera = app.world_mut().get_mut::<Camera>(camera).ok_or("camera")?;
            camera.computed.target_info = Some(RenderTargetInfo {
                physical_size: target,
                scale_factor: 1.0,
            });
            camera.viewport = Some(Viewport {
                physical_size: target,
                ..default()
            });
        }
        app.world_mut().resource_mut::<UiScale>().0 = (1280.0 / design.x).min(800.0 / design.y);
        for _ in 0..5 {
            app.update();
        }
        let world = app.world_mut();
        let (board, board_transform, view) = world
            .query_filtered::<(&ComputedNode, &UiGlobalTransform, &UiTransform), With<BoardContent>>()
            .single(world)
            .map_err(|error| error.to_string())?;
        let board_center = board_transform.affine().translation.x;
        let board_height = board.size().y;
        let board_width = board.size().x * view.scale.x;
        assert_eq!(view.scale, Vec2::ONE);
        assert!((board_center - 640.0).abs() <= 1.0);
        let viewport = world
            .query_filtered::<&ComputedNode, With<BoardViewport>>()
            .single(world)
            .map_err(|error| error.to_string())?;
        assert!(viewport.size().y <= 800.0);
        assert!(board_height <= viewport.size().y + 1.0);
        let (side, side_transform) = world
            .query_filtered::<(&ComputedNode, &UiGlobalTransform), With<SideScroll>>()
            .single(world)
            .map_err(|error| error.to_string())?;
        assert!(
            board_center + board_width / 2.0
                <= side_transform.affine().translation.x - side.size().x / 2.0 + 1.0
        );
        let frame = world
            .query_filtered::<&UiGlobalTransform, With<CockpitFrame>>()
            .single(world)
            .map_err(|error| error.to_string())?;
        assert!((frame.affine().translation.x - 640.0).abs() <= 1.0);

        let board_entity = world
            .query_filtered::<Entity, With<BoardContent>>()
            .single(world)
            .map_err(|error| error.to_string())?;
        let scale = world
            .get::<BoardScale>(board_entity)
            .ok_or("board scale")?
            .0;
        assert!(scale < 1.0);
        let (text_entity, font) = world
            .query_filtered::<(Entity, &TextFont), With<super::super::board_view::ZoomBase>>()
            .iter(world)
            .find_map(|(entity, font)| match font.font_size {
                FontSize::Px(font_size) => Some((entity, font_size)),
                _ => None,
            })
            .ok_or("board font")?;
        {
            let mut state = app
                .world()
                .resource::<super::super::state::Shared>()
                .0
                .lock()
                .map_err(|error| error.to_string())?;
            let Phase::Playing(playing) = &mut state.phase else {
                return Err("game".into());
            };
            playing.board_view.zoom = 1.5;
            playing.board_view.pan = Vec2::new(30.0, -20.0);
        }
        for _ in 0..5 {
            app.update();
        }
        let world = app.world_mut();
        let zoomed_scale = world
            .get::<BoardScale>(board_entity)
            .ok_or("board scale")?
            .0;
        assert!((zoomed_scale / scale - 1.5).abs() < 0.01);
        let FontSize::Px(zoomed_font) = world
            .get::<TextFont>(text_entity)
            .ok_or("board font")?
            .font_size
        else {
            return Err("pixel font".into());
        };
        assert!((zoomed_font / font - 1.5).abs() < 0.01);
        let board = world.get::<ComputedNode>(board_entity).ok_or("board")?;
        let board_transform = world
            .get::<UiGlobalTransform>(board_entity)
            .ok_or("board transform")?;
        let ui_scale = world.resource::<UiScale>().0;
        assert!((board.size().y / board_height - 1.5).abs() < 0.01);
        assert!((board_transform.affine().translation.x - (640.0 + 30.0 * ui_scale)).abs() <= 2.0);
        for _ in 0..5 {
            app.update();
        }
        let stable_scale = app
            .world()
            .get::<BoardScale>(board_entity)
            .ok_or("board scale")?
            .0;
        assert!((stable_scale - zoomed_scale).abs() < 0.001);
        {
            let mut state = app
                .world()
                .resource::<super::super::state::Shared>()
                .0
                .lock()
                .map_err(|error| error.to_string())?;
            let Phase::Playing(playing) = &mut state.phase else {
                return Err("game".into());
            };
            playing.board_view.zoom = 1.0;
            playing.board_view.pan = Vec2::ZERO;
        }
        for _ in 0..5 {
            app.update();
        }
        let world = app.world();
        let restored_scale = world
            .get::<BoardScale>(board_entity)
            .ok_or("board scale")?
            .0;
        let restored_height = world
            .get::<ComputedNode>(board_entity)
            .ok_or("board")?
            .size()
            .y;
        assert!((restored_scale - scale).abs() < 0.001);
        assert!((restored_height - board_height).abs() <= 1.0);
        app.world()
            .resource::<super::super::state::Shared>()
            .0
            .lock()
            .map_err(|error| error.to_string())?
            .leave_game();
        Ok(())
    }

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
}
