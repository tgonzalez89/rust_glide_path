//! Standalone editing mode using the game's decoded artwork and reference coordinates.

use std::path::Path;

use bevy::input::ButtonState;
use bevy::input::keyboard::KeyboardInput;
use bevy::input::mouse::MouseWheel;
use bevy::input_focus::InputFocus;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::{EditableText, TextReadWriteMode};
use bevy::ui_widgets::{Activate, Button};
use bevy::window::{PrimaryWindow, WindowCloseRequested};
use glide_path_rules::{FaultId, ModuleTag};
use rand::seq::SliceRandom;

use super::draw::SkinArt;
use super::widgets::text_box;
use super::{ACCENT, BACKGROUND, BUTTON, ERROR_COLOR, PANEL, TEXT_COLOR};
use crate::ui::art::{Anchor, ArtKey, Board};
use crate::ui::skin::editor::{Document, Properties, Target, targets, wrap_rotation};
use crate::ui::skin::{SKIN_FILE, Skin, TokenKind};

const LEFT: f32 = 300.0;
const RIGHT: f32 = 300.0;
const TOP: f32 = 70.0;
const FOOT: f32 = 100.0;
const PAGE: usize = 12;
const TOKEN_REFERENCE: f32 = 55.0;

#[derive(Component, Debug)]
struct Canvas;
#[derive(Component, Debug)]
struct Drawing;
#[derive(Component, Debug)]
struct Chrome;
#[derive(Component, Debug)]
struct Status;
#[derive(Component, Debug)]
struct InspectorBody;
#[derive(Component, Debug)]
struct ValidationMessage;

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Board(i32),
    Select(usize),
    Page(i32),
    Fit,
    Samples,
    AllElements,
    FlipFaults,
    Tokens,
    Token(TokenKind),
    TokenScale,
    TokenReset,
    PreviewTurn(i32),
    PreviewReset,
    FineTuning,
    CustomPivot,
    Apply,
    Scale,
    Undo,
    Redo,
    Save,
    Close,
    Discard,
}

#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    X,
    Y,
    Width,
    Height,
    Angle,
    PivotX,
    PivotY,
    Scale,
    Step,
    TokenScale,
}

#[derive(Debug, Clone, Copy)]
enum Drag {
    Move {
        start: Vec2,
        properties: Properties,
    },
    Resize {
        start: Vec2,
        properties: Properties,
    },
    Pan {
        start: Vec2,
        pan: Vec2,
    },
    Rotate {
        last: f32,
        turn: f32,
        properties: Properties,
    },
    Pivot {
        properties: Properties,
    },
}

#[derive(Resource, Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "Independent redraw, preview and close-confirmation flags"
)]
struct Editor {
    document: Document,
    board: usize,
    selected: usize,
    page: usize,
    zoom: f32,
    pan: Vec2,
    viewport: Vec2,
    drag: Option<Drag>,
    chrome_dirty: bool,
    canvas_dirty: bool,
    samples: bool,
    show_all: bool,
    faults_face_up: bool,
    fault_order: [FaultId; FaultId::ALL.len()],
    token_screen: bool,
    token: TokenKind,
    preview_turn: f32,
    fine_tuning: bool,
    inspector_scroll: f32,
    errors: Vec<(Field, String)>,
    closing: bool,
    message: String,
}

impl Editor {
    fn new(document: Document, message: String) -> Self {
        Self {
            document,
            board: 0,
            selected: 0,
            page: 0,
            zoom: 1.0,
            pan: Vec2::ZERO,
            viewport: Vec2::ZERO,
            drag: None,
            chrome_dirty: true,
            canvas_dirty: true,
            samples: true,
            show_all: false,
            faults_face_up: false,
            fault_order: FaultId::ALL,
            token_screen: false,
            token: TokenKind::Trainee,
            preview_turn: 0.0,
            fine_tuning: false,
            inspector_scroll: 0.0,
            errors: Vec::new(),
            closing: false,
            message,
        }
    }

    fn target(&self) -> Option<Target> {
        if self.token_screen {
            return None;
        }
        targets(self.document.skin.plates.get(self.board)?)
            .get(self.selected)
            .copied()
    }

    fn properties(&self) -> Option<Properties> {
        self.target_properties(self.target()?)
    }

    fn target_properties(&self, target: Target) -> Option<Properties> {
        let plate = self.document.skin.plates.get(self.board)?;
        let mut p = target.properties(plate)?;
        if let Target::Origin(board) = target
            && let Some(module) = self.document.skin.plates.iter().find(|p| p.board == board)
        {
            p.bounds.w = module.width * module.scale / plate.scale;
            p.bounds.h = module.height * module.scale / plate.scale;
        }
        Some(p)
    }

    fn sample_art(&self, target: Target) -> Option<ArtKey> {
        let plate = self.document.skin.plates.get(self.board)?;
        if self.faults_face_up
            && let Target::Anchor(i) = target
            && let Some((Anchor::ModuleCell(ModuleTag::SystemFaults, n), _)) = plate.anchors.get(i)
        {
            return self
                .fault_order
                .get(*n)
                .map(|fault| ArtKey::Fault(Some(*fault)));
        }
        target.art(plate)
    }

    fn token_kind(&self) -> Option<TokenKind> {
        if self.token_screen {
            Some(self.token)
        } else {
            TokenKind::of(self.sample_art(self.target()?)?)
        }
    }

    fn sample_bounds(&self, target: Target, p: Properties) -> crate::ui::layout::Rect {
        self.sample_art(target)
            .map_or(p.bounds, |key| self.document.skin.token_rect(key, p.bounds))
    }

    fn flip_faults(&mut self) {
        self.faults_face_up = !self.faults_face_up;
        if self.faults_face_up {
            let previous = self.fault_order;
            let mut rng = rand::rng();
            while self.fault_order == previous {
                self.fault_order.shuffle(&mut rng);
            }
        }
    }

    fn refresh(&mut self) {
        self.chrome_dirty = true;
        self.canvas_dirty = true;
    }

    fn indicator(&self) -> bool {
        self.target()
            .zip(self.document.skin.plates.get(self.board))
            .is_some_and(|(target, plate)| target.supports_pivot(plate))
    }

    fn selection_changed(&mut self) {
        self.preview_turn = 0.0;
        self.inspector_scroll = 0.0;
        self.errors.clear();
    }

    fn preview_step(&self) -> f32 {
        self.target()
            .zip(self.document.skin.plates.get(self.board))
            .map_or(1.0, |(target, plate)| target.preview_step(plate))
    }

    fn snap(&self, value: f32) -> f32 {
        if self.fine_tuning {
            value
        } else {
            value.round()
        }
    }

    fn sample_turn(&self, p: Properties) -> f32 {
        p.angle.unwrap_or(if self.indicator() {
            self.preview_turn
        } else {
            0.0
        })
    }

    fn value(&self, field: Field) -> Option<f32> {
        if field == Field::TokenScale {
            return Some(self.document.skin.token_scale(self.token_kind()?));
        }
        if field == Field::Scale {
            return self.document.skin.plates.get(self.board).map(|p| p.scale);
        }
        let p = self.properties()?;
        Some(match field {
            Field::X => p.bounds.x,
            Field::Y => p.bounds.y,
            Field::Width => p.bounds.w,
            Field::Height => p.bounds.h,
            Field::Angle => p.angle?,
            Field::PivotX => p.pivot.map_or(p.bounds.w / 2.0, |v| v.0),
            Field::PivotY => p.pivot.map_or(p.bounds.h / 2.0, |v| v.1),
            Field::Step => p.step?,
            Field::Scale | Field::TokenScale => return None,
        })
    }

    fn fit(&mut self) {
        if self.token_screen {
            let rect = crate::ui::layout::Rect::new(0.0, 0.0, TOKEN_REFERENCE, TOKEN_REFERENCE);
            self.fit_bounds(rect.union(self.document.skin.token_rect(self.token.art(), rect)));
            return;
        }
        if let Some(plate) = self.document.skin.plates.get(self.board) {
            let bounds = targets(plate)
                .iter()
                .enumerate()
                .filter_map(|(index, target)| {
                    let p = if index == self.selected || self.show_all {
                        self.target_properties(*target)
                    } else {
                        target.properties(plate)
                    }?;
                    Some((index, *target, p))
                })
                .fold(
                    crate::ui::layout::Rect::new(0.0, 0.0, plate.width, plate.height),
                    |bounds, (index, target, p)| {
                        let turn = if index == self.selected {
                            self.sample_turn(p)
                        } else {
                            p.angle.unwrap_or(0.0)
                        };
                        let sample = if self.show_all || (self.samples && index == self.selected) {
                            self.sample_bounds(target, p)
                        } else {
                            p.bounds
                        };
                        let bounds = bounds
                            .union(p.bounds)
                            .union(p.bounds.turned(turn, p.pivot))
                            .union(sample.turned(turn, p.pivot));
                        p.pivot.map_or(bounds, |(x, y)| {
                            bounds.union(crate::ui::layout::Rect::new(
                                p.bounds.x + x,
                                p.bounds.y + y,
                                1.0,
                                1.0,
                            ))
                        })
                    },
                );
            self.fit_bounds(bounds);
        }
    }

    fn fit_bounds(&mut self, bounds: crate::ui::layout::Rect) {
        self.zoom = ((self.viewport.x - 32.0) / bounds.w)
            .min((self.viewport.y - 32.0) / bounds.h)
            .max(0.01);
        self.pan = (self.viewport - Vec2::new(bounds.w, bounds.h) * self.zoom) / 2.0
            - Vec2::new(bounds.x, bounds.y) * self.zoom;
        self.canvas_dirty = true;
    }

    fn change(&mut self, properties: Properties) {
        if let Some(target) = self.target() {
            match self.document.change(self.board, target, properties) {
                Ok(()) => {
                    self.canvas_dirty = true;
                    "Edited. Save writes geometry only; images are unchanged."
                        .clone_into(&mut self.message);
                }
                Err(error) => self.message = error,
            }
        }
    }

    fn save(&mut self) {
        match self.document.save() {
            Ok(backup) => {
                self.message = format!("Saved. Original backed up to {}", backup.display());
                self.closing = false;
            }
            Err(error) => self.message = format!("Save failed: {error}"),
        }
        self.refresh();
    }

    fn close(&mut self, exit: &mut MessageWriter<AppExit>) {
        self.document.finish_gesture();
        self.drag = None;
        if self.document.dirty() {
            self.closing = true;
            "Unsaved edits: Save, or choose Discard & close.".clone_into(&mut self.message);
            self.refresh();
        } else {
            exit.write(AppExit::Success);
        }
    }
}

pub(in crate::ui) fn run(path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    if path.file_name().is_none_or(|name| name != SKIN_FILE) {
        return Err("pass the path to an existing skin.ron file".into());
    }
    let document = Document::open(path)?;
    let folder = document
        .path
        .parent()
        .ok_or("skin has no parent directory")?;
    let name = folder
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("skin directory needs a UTF-8 name")?;
    let root = folder.parent().ok_or("skin directory has no parent")?;
    let (skin, diagnostics) = Skin::read(root, name)?.ok_or("skin.ron disappeared")?;
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Glide Path - Skin Editor".to_owned(),
                    resolution: (1400, 950).into(),
                    resize_constraints: WindowResizeConstraints {
                        min_width: 1100.0,
                        min_height: 750.0,
                        ..default()
                    },
                    ..default()
                }),
                close_when_requested: false,
                ..default()
            })
            .set(bevy::winit::WinitPlugin {
                run_on_any_thread: cfg!(test),
            }),
    );
    super::use_bundled_font(&mut app)?;
    let (art, image_diagnostics) = SkinArt::from_layers(
        root,
        vec![(name, skin)],
        &mut app.world_mut().resource_mut::<Assets<Image>>(),
    );
    let mut diagnostics = diagnostics;
    diagnostics.extend(image_diagnostics);
    for diagnostic in &diagnostics {
        warn!("{diagnostic}");
    }
    let message = if diagnostics.is_empty() {
        "Choose a space. Drag to move; drag its bottom-right handle to resize.".to_owned()
    } else {
        diagnostics.join("\n")
    };
    app.insert_resource(art)
        .insert_resource(Editor::new(document, message))
        .insert_resource(ClearColor(BACKGROUND))
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (input, apply_on_enter, validate_fields, rebuild, status).chain(),
        )
        .add_observer(activate);
    if app.run().is_error() {
        Err("the skin editor exited with an error".into())
    } else {
        Ok(())
    }
}

fn setup(mut commands: Commands) {
    commands.spawn(Camera2d);
    commands.spawn((
        Canvas,
        Node {
            position_type: PositionType::Absolute,
            left: px(LEFT),
            top: px(TOP),
            overflow: Overflow::clip(),
            ..default()
        },
        BackgroundColor(Color::srgb(0.07, 0.08, 0.10)),
    ));
    commands.spawn((
        Status,
        Text::new(""),
        TextFont::from_font_size(14.0),
        TextColor(TEXT_COLOR),
        Node {
            position_type: PositionType::Absolute,
            left: px(16),
            right: px(16),
            bottom: px(12),
            height: px(FOOT - 12.0),
            ..default()
        },
    ));
}

fn text(value: impl Into<String>, size: f32) -> impl Bundle {
    (
        Text::new(value),
        TextFont::from_font_size(size),
        TextColor(TEXT_COLOR),
    )
}

fn button(action: Action, label: impl Into<String>) -> impl Bundle {
    (
        Button,
        Hovered::default(),
        action,
        Node {
            min_height: px(32),
            padding: UiRect::all(px(6)),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..default()
        },
        BackgroundColor(BUTTON),
        children![text(label, 14.0)],
    )
}

fn row() -> Node {
    Node {
        column_gap: px(6),
        align_items: AlignItems::Center,
        ..default()
    }
}

fn checkbox(action: Action, label: &str, checked: bool) -> impl Bundle {
    (
        Button,
        action,
        Node {
            min_height: px(28),
            column_gap: px(6),
            align_items: AlignItems::Center,
            ..default()
        },
        children![
            (
                Node {
                    width: px(16),
                    height: px(16),
                    border: UiRect::all(px(1)),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
                BorderColor::all(ACCENT),
                text(if checked { "X" } else { "" }, 12.0)
            ),
            text(label, 14.0),
        ],
    )
}

fn property_field(
    parent: &mut ChildSpawnerCommands,
    editor: &Editor,
    field: Field,
    label: &str,
    enabled: bool,
) {
    let Some(value) = editor.value(field) else {
        return;
    };
    parent.spawn(row()).with_children(|r| {
        r.spawn((
            text(label, 14.0),
            Node {
                width: px(85),
                ..default()
            },
        ));
        r.spawn((
            text_box(
                value.to_string(),
                if enabled {
                    TextReadWriteMode::Editable
                } else {
                    TextReadWriteMode::ReadOnly
                },
            ),
            field,
            BorderColor::all(ACCENT.with_alpha(0.35)),
        ))
        .insert((
            Node {
                height: px(30),
                flex_grow: 1.0,
                padding: UiRect::all(px(5)),
                border: UiRect::all(px(1)),
                ..default()
            },
            TextFont::from_font_size(14.0),
        ));
    });
}

#[expect(
    clippy::too_many_lines,
    reason = "The small editor's controls are laid out together"
)]
fn chrome(commands: &mut Commands, editor: &Editor) {
    commands
        .spawn((
            Chrome,
            Node {
                position_type: PositionType::Absolute,
                top: px(12),
                left: px(16),
                right: px(16),
                column_gap: px(8),
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .with_children(|bar| {
            bar.spawn(text("Skin Editor", 22.0));
            bar.spawn(button(
                Action::Tokens,
                if editor.token_screen {
                    "Back to boards"
                } else {
                    "Tokens"
                },
            ));
            bar.spawn(button(Action::Fit, "Fit board"));
            bar.spawn(button(
                Action::Samples,
                if editor.samples {
                    "Hide sample piece"
                } else {
                    "Show sample piece"
                },
            ));
            bar.spawn(button(Action::Undo, "Undo"));
            bar.spawn(button(Action::Redo, "Redo"));
            bar.spawn(button(Action::Save, "Save"));
            bar.spawn(button(Action::Close, "Close"));
            bar.spawn(checkbox(
                Action::FineTuning,
                "Fine tuning (fractions)",
                editor.fine_tuning,
            ));
            bar.spawn(checkbox(
                Action::AllElements,
                "Show all elements",
                editor.show_all,
            ));
            if editor.closing {
                bar.spawn(button(Action::Discard, "Discard & close"));
            }
        });
    if editor.token_screen {
        token_chrome(commands, editor);
        return;
    }
    let Some(plate) = editor.document.skin.plates.get(editor.board) else {
        return;
    };
    let all = targets(plate);
    commands
        .spawn((
            Chrome,
            Node {
                position_type: PositionType::Absolute,
                top: px(TOP),
                left: px(12),
                width: px(LEFT - 24.0),
                flex_direction: FlexDirection::Column,
                row_gap: px(5),
                padding: UiRect::all(px(8)),
                ..default()
            },
            BackgroundColor(PANEL),
        ))
        .with_children(|list| {
            list.spawn(text(
                format!("{:?} - {} x {}", plate.board, plate.width, plate.height),
                18.0,
            ));
            list.spawn(row()).with_children(|buttons| {
                buttons.spawn(button(Action::Board(-1), "Previous board"));
                buttons.spawn(button(Action::Board(1), "Next board"));
            });
            list.spawn(text("Spaces / marker positions", 16.0));
            for (index, target) in all.iter().enumerate().skip(editor.page * PAGE).take(PAGE) {
                let selected = if index == editor.selected { "> " } else { "" };
                list.spawn(button(
                    Action::Select(index),
                    format!("{selected}{}", target.label(plate)),
                ));
            }
            list.spawn(row()).with_children(|buttons| {
                buttons.spawn(button(Action::Page(-1), "Previous"));
                buttons.spawn(button(Action::Page(1), "Next"));
                buttons.spawn(text(
                    format!("{}/{}", editor.page + 1, all.len().div_ceil(PAGE)),
                    13.0,
                ));
            });
            if plate.board == Board::Faults {
                list.spawn(button(
                    Action::FlipFaults,
                    if editor.faults_face_up {
                        "Flip alarms (show backs)"
                    } else {
                        "Flip alarms (show fronts)"
                    },
                ));
            }
        });
    commands.spawn((
        Chrome,
        Node {
            position_type: PositionType::Absolute,
            top: px(TOP), right: px(12), width: px(RIGHT - 24.0),
            bottom: px(FOOT),
            overflow: Overflow::clip(),
            ..default()
        },
        BackgroundColor(PANEL),
    )).with_children(|panel| {
        panel.spawn((
            InspectorBody,
            Node { width: percent(100), flex_direction: FlexDirection::Column, row_gap: px(4), padding: UiRect::all(px(8)), ..default() },
            UiTransform::from_translation(Val2::px(0.0, -editor.inspector_scroll)),
        )).with_children(|inspector| {
        inspector.spawn(text("Reference-canvas properties", 17.0));
        if let (Some(target), Some(p)) = (editor.target(), editor.properties()) {
            inspector.spawn(text(target.label(plate), 14.0));
            for (field, label) in [
                (Field::X, "X"),
                (Field::Y, "Y"),
                (Field::Width, "Width"),
                (Field::Height, "Height"),
            ] {
                if !matches!(target, Target::Origin(_)) || matches!(field, Field::X | Field::Y) {
                    property_field(inspector, editor, field, label, true);
                }
            }
            if let Target::Origin(board) = target {
                if let Some(module) = editor.document.skin.plates.iter().find(|p| p.board == board) {
                    inspector.spawn(text(format!("Plain {board:?} board preview.\nGame scale: {} (edit on its own board screen).\nSize on Main: {} x {}.\nOrigin is the board's top-left in Main coordinates.", module.scale, p.bounds.w, p.bounds.h), 12.0));
                } else {
                    inspector.spawn((text(format!("No {board:?} plate geometry in this skin; preview size is unavailable."), 12.0), TextColor(ERROR_COLOR)));
                }
            }
            if p.angle.is_some() {
                property_field(inspector, editor, Field::Angle, "Angle (CW)", true);
            }
            if p.step.is_some() {
                property_field(inspector, editor, Field::Step, "Step deg", true);
            }
            if target.supports_pivot(plate) {
                inspector.spawn(checkbox(Action::CustomPivot, "Custom pivot (advanced)", p.pivot.is_some()));
                inspector.spawn(text(
                    format!("Center: ({}, {}).\nPivot is LOCAL to this space, not board X/Y.", p.bounds.w / 2.0, p.bounds.h / 2.0),
                    12.0,
                ));
                if p.pivot.is_some() {
                    property_field(inspector, editor, Field::PivotX, "Pivot X", true);
                    property_field(inspector, editor, Field::PivotY, "Pivot Y", true);
                    inspector.spawn(text("Drag the red pivot point to move it.", 12.0));
                }
            }
            inspector.spawn(button(Action::Apply, "Apply properties"));
            token_controls(inspector, editor);
            inspector.spawn((ValidationMessage, text("", 12.0))).insert(TextColor(ERROR_COLOR));
            if target.supports_pivot(plate) {
                inspector.spawn(text(format!("Preview deg: {}", editor.preview_turn), 14.0));
                inspector.spawn(row()).with_children(|r| {
                    r.spawn(button(Action::PreviewTurn(-1), "Rotate -"));
                    r.spawn(button(Action::PreviewTurn(1), "Rotate +"));
                    r.spawn(button(Action::PreviewReset, "Reset"));
                });
            }
        }
        property_field(inspector, editor, Field::Scale, "Game scale", true);
        inspector.spawn(button(Action::Scale, "Apply game scale"));
        inspector.spawn(text(
            "Mouse wheel: zoom / scroll inspector\nMiddle drag: pan\nBottom-right handle: resize\nTop-left R handle: rotate\nArrows: move; Shift+arrows: move 10 steps\nCtrl+arrows: resize\nCtrl+Shift+arrows: resize 10 steps\nQ / E: rotate - / +; Shift: larger steps\nHold movement / rotation / resize keys to repeat\nEnter in a field: apply properties / scale\nCtrl+Z / Ctrl+Y: undo / redo\nCtrl+S: save\n\nIndicator rotation is a preview; Axis step and marker rotation are saved.",
            12.0,
        ));
        });
    });
}

fn token_controls(parent: &mut ChildSpawnerCommands, editor: &Editor) {
    if let Some(kind) = editor.token_kind() {
        parent.spawn(text(format!("{}: global size", kind.label()), 13.0));
        property_field(parent, editor, Field::TokenScale, "Token scale", true);
        parent.spawn(button(Action::TokenScale, "Apply token scale"));
        parent.spawn(button(Action::TokenReset, "Reset token scale to 1"));
        parent.spawn(text(
            "Shared by all faces and all board locations.\nSpace geometry stays unchanged.",
            12.0,
        ));
    }
}

fn token_chrome(commands: &mut Commands, editor: &Editor) {
    commands
        .spawn((
            Chrome,
            Node {
                position_type: PositionType::Absolute,
                top: px(TOP),
                left: px(12),
                width: px(LEFT - 24.0),
                padding: UiRect::all(px(8)),
                row_gap: px(5),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            BackgroundColor(PANEL),
        ))
        .with_children(|list| {
            list.spawn(text("Tokens", 18.0));
            for kind in TokenKind::ALL.iter().skip(editor.page * PAGE).take(PAGE) {
                list.spawn(button(
                    Action::Token(*kind),
                    format!(
                        "{}{}",
                        if *kind == editor.token { "> " } else { "" },
                        kind.label()
                    ),
                ));
            }
            list.spawn(row()).with_children(|r| {
                r.spawn(button(Action::Page(-1), "Previous"));
                r.spawn(button(Action::Page(1), "Next"));
                r.spawn(text(
                    format!(
                        "{}/{}",
                        editor.page + 1,
                        TokenKind::ALL.len().div_ceil(PAGE)
                    ),
                    13.0,
                ));
            });
        });
    commands.spawn((
        Chrome,
        Node {
            position_type: PositionType::Absolute,
            top: px(TOP),
            right: px(12),
            bottom: px(FOOT),
            width: px(RIGHT - 24.0),
            overflow: Overflow::clip(),
            ..default()
        },
        BackgroundColor(PANEL),
    )).with_children(|panel| {
        panel.spawn((
            InspectorBody,
            Node {
                width: percent(100),
                padding: UiRect::all(px(8)),
                row_gap: px(5),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            UiTransform::from_translation(Val2::px(0.0, -editor.inspector_scroll)),
        )).with_children(|inspector| {
            token_controls(inspector, editor);
            let size = TOKEN_REFERENCE * editor.document.skin.token_scale(editor.token);
            inspector.spawn(text(format!("Reference space: 55 x 55\nToken size: {size:.2} x {size:.2}\n\nKeep base spaces consistent and adjust appearance here.\nEnter applies the scale.\nMouse wheel zooms; middle drag pans.\nFit board frames the preview.\nCtrl+Z / Ctrl+Y: undo / redo\nCtrl+S: save"), 13.0));
            inspector.spawn((ValidationMessage, text("", 12.0))).insert(TextColor(ERROR_COLOR));
        });
    });
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "Bevy system parameters are passed by value"
)]
#[expect(
    clippy::type_complexity,
    reason = "Query matches the two editor-owned UI root types"
)]
fn rebuild(
    mut commands: Commands,
    mut editor: ResMut<Editor>,
    art: Res<SkinArt>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut canvas: Query<(Entity, &mut Node), With<Canvas>>,
    old: Query<Entity, Or<(With<Drawing>, With<Chrome>)>>,
    drawings: Query<(), With<Drawing>>,
) {
    let Ok(window) = windows.single() else { return };
    let Ok((canvas_entity, mut node)) = canvas.single_mut() else {
        return;
    };
    let viewport = Vec2::new(window.width() - LEFT - RIGHT, window.height() - TOP - FOOT);
    if editor.viewport != viewport {
        editor.viewport = viewport;
        node.width = px(viewport.x);
        node.height = px(viewport.y);
        editor.fit();
    }
    if !editor.chrome_dirty && !editor.canvas_dirty {
        return;
    }
    for entity in &old {
        if (drawings.contains(entity) && editor.canvas_dirty)
            || (!drawings.contains(entity) && editor.chrome_dirty)
        {
            commands.entity(entity).despawn();
        }
    }
    if editor.chrome_dirty {
        chrome(&mut commands, &editor);
        editor.chrome_dirty = false;
    }
    if editor.canvas_dirty {
        draw_canvas(&mut commands, canvas_entity, &editor, &art);
        editor.canvas_dirty = false;
    }
}

fn placed(x: f32, y: f32, w: f32, h: f32) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: px(x),
        top: px(y),
        width: px(w),
        height: px(h),
        ..default()
    }
}

fn draw_sample(
    drawing: &mut ChildSpawnerCommands,
    editor: &Editor,
    art: &SkinArt,
    target: Target,
    p: Properties,
) {
    if matches!(target, Target::Origin(board) if !editor.document.skin.plates.iter().any(|p| p.board == board))
    {
        return;
    }
    let b = editor.sample_bounds(target, p);
    let zoom = editor.zoom;
    let position = editor.pan + Vec2::new(b.x, b.y) * zoom;
    let node = placed(position.x, position.y, b.w * zoom, b.h * zoom);
    if let Some((image, _)) = editor.sample_art(target).and_then(|key| art.image(key)) {
        let pivot = p.pivot.map_or(Vec2::ZERO, |(x, y)| {
            Vec2::new(x - b.w / 2.0, y - b.h / 2.0) * zoom
        });
        let turn = if editor.target() == Some(target) {
            editor.sample_turn(p)
        } else {
            p.angle.unwrap_or(0.0)
        };
        drawing.spawn((
            node,
            ImageNode::new(image),
            super::animate::resting(turn, pivot),
        ));
    } else if matches!(target, Target::Origin(_)) {
        drawing.spawn((
            node,
            BackgroundColor(PANEL),
            children![text("Module board image missing", 14.0)],
        ));
    }
}

fn draw_samples(drawing: &mut ChildSpawnerCommands, editor: &Editor, art: &SkinArt) {
    let Some(plate) = editor.document.skin.plates.get(editor.board) else {
        return;
    };
    for (index, target) in targets(plate).iter().enumerate() {
        if (editor.show_all || (editor.samples && index == editor.selected))
            && let Some(p) = editor.target_properties(*target)
        {
            draw_sample(drawing, editor, art, *target, p);
        }
    }
}

fn draw_canvas(commands: &mut Commands, parent: Entity, editor: &Editor, art: &SkinArt) {
    if editor.token_screen {
        draw_token_canvas(commands, parent, editor, art);
        return;
    }
    let Some(plate) = editor.document.skin.plates.get(editor.board) else {
        return;
    };
    let zoom = editor.zoom;
    commands.entity(parent).with_children(|canvas| {
        canvas
            .spawn((
                Drawing,
                Node {
                    width: percent(100),
                    height: percent(100),
                    ..default()
                },
            ))
            .with_children(|drawing| {
                let image_node = placed(
                    editor.pan.x,
                    editor.pan.y,
                    plate.width * zoom,
                    plate.height * zoom,
                );
                if let Some((image, _)) = art.image(ArtKey::Plate(plate.board)) {
                    drawing.spawn((image_node, ImageNode::new(image)));
                } else {
                    drawing.spawn((
                        image_node,
                        BackgroundColor(PANEL),
                        children![text("Board image missing", 18.0)],
                    ));
                }
                draw_samples(drawing, editor, art);
                for (index, target) in targets(plate).iter().enumerate() {
                    let Some(p) = editor.target_properties(*target) else {
                        continue;
                    };
                    let b = p.bounds;
                    let position = editor.pan + Vec2::new(b.x, b.y) * zoom;
                    let selected = index == editor.selected;
                    let origin = matches!(target, Target::Origin(_));
                    let (w, h) = if origin && !selected && !editor.show_all {
                        (8.0, 8.0)
                    } else {
                        (b.w * zoom, b.h * zoom)
                    };
                    let mut node = placed(position.x, position.y, w, h);
                    node.border = UiRect::all(px(if selected { 2 } else { 1 }));
                    drawing.spawn((
                        node,
                        BorderColor::all(if selected {
                            Color::srgb(1.0, 0.85, 0.15)
                        } else {
                            ACCENT.with_alpha(0.45)
                        }),
                    ));
                    if selected {
                        drawing.spawn((
                            placed(
                                if origin {
                                    position.x - 4.0
                                } else {
                                    position.x + b.w * zoom - 5.0
                                },
                                if origin {
                                    position.y - 4.0
                                } else {
                                    position.y + b.h * zoom - 5.0
                                },
                                10.0,
                                10.0,
                            ),
                            BackgroundColor(Color::srgb(1.0, 0.85, 0.15)),
                        ));
                        if p.angle.is_some() || target.supports_pivot(plate) {
                            drawing.spawn((
                                placed(position.x - 22.0, position.y - 22.0, 18.0, 18.0),
                                BackgroundColor(ACCENT),
                                children![text("R", 12.0)],
                            ));
                        }
                        if let Some((x, y)) = p.pivot {
                            drawing.spawn((
                                placed(
                                    position.x + x * zoom - 3.0,
                                    position.y + y * zoom - 3.0,
                                    6.0,
                                    6.0,
                                ),
                                BackgroundColor(ERROR_COLOR),
                            ));
                        }
                    }
                }
            });
    });
}

fn draw_token_canvas(commands: &mut Commands, parent: Entity, editor: &Editor, art: &SkinArt) {
    let reference = crate::ui::layout::Rect::new(0.0, 0.0, TOKEN_REFERENCE, TOKEN_REFERENCE);
    let bounds = editor
        .document
        .skin
        .token_rect(editor.token.art(), reference);
    let zoom = editor.zoom;
    commands.entity(parent).with_children(|canvas| {
        canvas
            .spawn((
                Drawing,
                Node {
                    width: percent(100),
                    height: percent(100),
                    ..default()
                },
            ))
            .with_children(|drawing| {
                let mut node = placed(
                    editor.pan.x,
                    editor.pan.y,
                    reference.w * zoom,
                    reference.h * zoom,
                );
                node.border = UiRect::all(px(2));
                drawing.spawn((node, BackgroundColor(PANEL), BorderColor::all(ACCENT)));
                if editor.samples || editor.show_all {
                    let position = editor.pan + Vec2::new(bounds.x, bounds.y) * zoom;
                    let node = placed(position.x, position.y, bounds.w * zoom, bounds.h * zoom);
                    if let Some((image, _)) = art.image(editor.token.art()) {
                        drawing.spawn((node, ImageNode::new(image)));
                    } else {
                        drawing.spawn((node, children![text("Token image missing", 16.0)]));
                    }
                }
                let mut outline = placed(
                    editor.pan.x,
                    editor.pan.y,
                    reference.w * zoom,
                    reference.h * zoom,
                );
                outline.border = UiRect::all(px(1));
                drawing.spawn((outline, BorderColor::all(ACCENT.with_alpha(0.6))));
            });
    });
}

fn field_value(editor: &Editor, values: &[(Field, String)], field: Field) -> Result<f32, String> {
    let text = &values
        .iter()
        .find(|(f, _)| *f == field)
        .ok_or_else(|| format!("Missing {field:?} field"))?
        .1;
    let mut value: f32 = text.trim().parse().map_err(|e| format!("{field:?}: {e}"))?;
    if !value.is_finite() {
        return Err(format!("{field:?} must be finite"));
    }
    if !matches!(field, Field::Scale | Field::Step | Field::TokenScale)
        && editor.value(field) != Some(value)
    {
        value = editor.snap(value);
    }
    if matches!(
        field,
        Field::Width | Field::Height | Field::Scale | Field::Step | Field::TokenScale
    ) && value <= 0.0
    {
        return Err(format!("{field:?} must be positive"));
    }
    if field == Field::Step && value > 360.0 {
        return Err("Step must not exceed 360 degrees".into());
    }
    if field == Field::Angle {
        value = wrap_rotation(value);
    }
    Ok(value)
}

fn edited_properties(editor: &Editor, values: &[(Field, String)]) -> Result<Properties, String> {
    let mut p = editor.properties().ok_or("No selected space")?;
    p.bounds.x = field_value(editor, values, Field::X)?;
    p.bounds.y = field_value(editor, values, Field::Y)?;
    if !matches!(editor.target(), Some(Target::Origin(_))) {
        p.bounds.w = field_value(editor, values, Field::Width)?;
        p.bounds.h = field_value(editor, values, Field::Height)?;
    }
    if p.angle.is_some() {
        p.angle = Some(field_value(editor, values, Field::Angle)?);
    }
    if p.pivot.is_some() {
        p.pivot = Some((
            field_value(editor, values, Field::PivotX)?,
            field_value(editor, values, Field::PivotY)?,
        ));
    }
    if p.step.is_some() {
        p.step = Some(field_value(editor, values, Field::Step)?);
    }
    Ok(p)
}

fn input_errors(editor: &Editor, values: &[(Field, String)]) -> Vec<(Field, String)> {
    let mut errors: Vec<_> = values
        .iter()
        .filter_map(|(field, _)| {
            field_value(editor, values, *field)
                .err()
                .map(|error| (*field, error))
        })
        .collect();
    if errors.is_empty()
        && let Some(target) = editor.target()
        && let Ok(p) = edited_properties(editor, values)
        && let Err(error) = editor.document.check_change(editor.board, target, p)
    {
        errors.extend(
            [Field::X, Field::Y, Field::Width, Field::Height].map(|field| (field, error.clone())),
        );
    }
    errors
}

fn validate_fields(
    mut editor: ResMut<Editor>,
    mut fields: Query<(&Field, &EditableText, &mut BorderColor)>,
    mut hints: Query<&mut Text, With<ValidationMessage>>,
) {
    let values: Vec<_> = fields
        .iter()
        .map(|(field, text, _)| (*field, text.value().to_string()))
        .collect();
    editor.errors = input_errors(&editor, &values);
    for (field, _, mut border) in &mut fields {
        *border = BorderColor::all(if editor.errors.iter().any(|(f, _)| f == field) {
            ERROR_COLOR
        } else {
            ACCENT.with_alpha(0.35)
        });
    }
    for mut hint in &mut hints {
        **hint = editor
            .errors
            .first()
            .map_or_else(String::new, |(_, error)| error.clone());
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "Bevy observer parameters are passed by value"
)]
fn activate(
    event: On<Activate>,
    actions: Query<&Action>,
    mut fields: Query<(&Field, &mut EditableText)>,
    mut editor: ResMut<Editor>,
    mut focus: ResMut<InputFocus>,
    mut exit: MessageWriter<AppExit>,
) {
    let Ok(action) = actions.get(event.entity) else {
        return;
    };
    editor.document.finish_gesture();
    editor.drag = None;
    let values: Vec<_> = fields
        .iter()
        .map(|(field, text)| (*field, text.value().to_string()))
        .collect();
    match *action {
        Action::Board(direction) => {
            editor.board = cycle(editor.board, editor.document.skin.plates.len(), direction);
            editor.selected = 0;
            editor.page = 0;
            editor.selection_changed();
            editor.fit();
        }
        Action::Select(index) => {
            editor.selected = index;
            editor.selection_changed();
            if matches!(editor.target(), Some(Target::Origin(_))) {
                editor.fit();
            }
        }
        Action::Page(direction) => {
            if editor.token_screen {
                editor.page = cycle(editor.page, TokenKind::ALL.len().div_ceil(PAGE), direction);
            } else if let Some(plate) = editor.document.skin.plates.get(editor.board) {
                editor.page = cycle(editor.page, targets(plate).len().div_ceil(PAGE), direction);
            }
        }
        Action::Fit => editor.fit(),
        Action::Samples => editor.samples = !editor.samples,
        Action::AllElements => editor.show_all = !editor.show_all,
        Action::FlipFaults => editor.flip_faults(),
        Action::Tokens => {
            editor.token_screen = !editor.token_screen;
            editor.page = if editor.token_screen {
                0
            } else {
                editor.selected / PAGE
            };
            editor.selection_changed();
            editor.fit();
        }
        Action::Token(kind) => {
            editor.token = kind;
            editor.selection_changed();
        }
        Action::TokenScale | Action::TokenReset => {
            apply_token_scale(&mut editor, &values, *action == Action::TokenReset);
        }
        Action::FineTuning => editor.fine_tuning = !editor.fine_tuning,
        Action::CustomPivot => {
            if let Some(mut p) = editor.properties()
                && editor.indicator()
            {
                p.pivot = if p.pivot.is_some() {
                    None
                } else {
                    Some((p.bounds.w / 2.0, p.bounds.h / 2.0))
                };
                editor.change(p);
            }
        }
        Action::PreviewTurn(direction) => {
            editor.preview_turn = wrap_rotation(
                editor.preview_turn
                    + if direction < 0 {
                        -editor.preview_step()
                    } else {
                        editor.preview_step()
                    },
            );
        }
        Action::PreviewReset => editor.preview_turn = 0.0,
        Action::Undo => editor.document.undo(),
        Action::Redo => editor.document.redo(),
        Action::Save => editor.save(),
        Action::Close => editor.close(&mut exit),
        Action::Discard => {
            if editor.closing {
                exit.write(AppExit::Success);
            }
        }
        Action::Apply => apply_properties(&mut editor, &values),
        Action::Scale => apply_game_scale(&mut editor, &values),
    }
    for (field, mut text) in &mut fields {
        if let Some(value) = editor.value(*field) {
            *text = EditableText::new(value.to_string());
        }
    }
    focus.clear();
    editor.refresh();
}

fn apply_properties(editor: &mut Editor, values: &[(Field, String)]) {
    let result = edited_properties(editor, values).and_then(|p| {
        let target = editor.target().ok_or("No selected space")?;
        editor.document.change(editor.board, target, p)
    });
    editor.message = match result {
        Ok(()) => "Applied properties.".to_owned(),
        Err(error) => format!("Not applied: {error}; restored last valid properties."),
    };
}

fn apply_game_scale(editor: &mut Editor, values: &[(Field, String)]) {
    let result = field_value(editor, values, Field::Scale)
        .and_then(|scale| editor.document.scale(editor.board, scale));
    editor.message = match result {
        Ok(()) => "Applied game scale (canvas zoom is separate).".to_owned(),
        Err(error) => format!("Not applied: {error}; restored game scale."),
    };
}

fn apply_token_scale(editor: &mut Editor, values: &[(Field, String)], reset: bool) {
    let result = editor
        .token_kind()
        .ok_or("No token selected".to_owned())
        .and_then(|kind| {
            let scale = if reset {
                Ok(1.0)
            } else {
                field_value(editor, values, Field::TokenScale)
            }?;
            editor.document.token_scale(kind, scale)
        });
    editor.message = match result {
        Ok(()) => "Applied global token scale; base spaces are unchanged.".to_owned(),
        Err(error) => format!("Not applied: {error}; restored token scale."),
    };
}

fn cycle(index: usize, count: usize, direction: i32) -> usize {
    if count == 0 {
        return 0;
    }
    if direction < 0 {
        (index + count - 1) % count
    } else {
        (index + 1) % count
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "Bevy system parameters are passed by value"
)]
fn apply_on_enter(
    keys: Res<ButtonInput<KeyCode>>,
    focus: Res<InputFocus>,
    fields: Query<&Field>,
    actions: Query<(Entity, &Action)>,
    mut commands: Commands,
) {
    if !(keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::NumpadEnter)) {
        return;
    }
    let Some(field) = focus.get().and_then(|entity| fields.get(entity).ok()) else {
        return;
    };
    let apply = match field {
        Field::Scale => Action::Scale,
        Field::TokenScale => Action::TokenScale,
        _ => Action::Apply,
    };
    if let Some((entity, _)) = actions.iter().find(|(_, action)| **action == apply) {
        commands.trigger(Activate { entity });
    } else {
        warn!("Cannot apply skin editor input: missing {apply:?} button");
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "Bevy system parameters are passed by value"
)]
#[expect(
    clippy::too_many_arguments,
    reason = "Editor input needs mouse, keyboard, focus and close requests"
)]
fn input(
    windows: Query<&Window, With<PrimaryWindow>>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    mut key_events: MessageReader<KeyboardInput>,
    mut wheel: MessageReader<MouseWheel>,
    mut closes: MessageReader<WindowCloseRequested>,
    mut focus: ResMut<InputFocus>,
    fields: Query<&Field>,
    mut editor: ResMut<Editor>,
    mut exit: MessageWriter<AppExit>,
    mut inspector: Query<(&ComputedNode, &mut UiTransform), With<InspectorBody>>,
) {
    if closes.read().next().is_some() {
        editor.close(&mut exit);
    }
    let typing = focus.get().is_some_and(|entity| fields.contains(entity));
    let repeats: Vec<_> = key_events
        .read()
        .filter(|event| event.repeat && event.state == ButtonState::Pressed)
        .map(|event| event.key_code)
        .collect();
    if !typing && editor.drag.is_none() {
        keyboard(&keys, &repeats, &mut editor);
    }
    let Ok(window) = windows.single() else { return };
    let scroll: f32 = wheel.read().map(|event| event.y).sum();
    let Some(cursor) = window.cursor_position() else {
        if buttons.just_released(MouseButton::Left) || buttons.just_released(MouseButton::Middle) {
            editor.document.finish_gesture();
            editor.drag = None;
            editor.refresh();
        }
        return;
    };
    let local = cursor - Vec2::new(LEFT, TOP);
    let inside = local.x >= 0.0
        && local.y >= 0.0
        && local.x <= editor.viewport.x
        && local.y <= editor.viewport.y;
    if local.x >= editor.viewport.x && scroll != 0.0 {
        for (body, mut transform) in &mut inspector {
            editor.inspector_scroll = (editor.inspector_scroll - scroll * 36.0)
                .clamp(0.0, (body.size().y - editor.viewport.y).max(0.0));
            transform.translation = Val2::px(0.0, -editor.inspector_scroll);
        }
    } else if inside && scroll != 0.0 && editor.drag.is_none() {
        let zoom = (editor.zoom * 1.12f32.powf(scroll.clamp(-10.0, 10.0))).clamp(0.01, 8.0);
        editor.pan = local - (local - editor.pan) * (zoom / editor.zoom);
        editor.zoom = zoom;
        editor.canvas_dirty = true;
    }
    if inside && buttons.just_pressed(MouseButton::Middle) {
        focus.clear();
        editor.drag = Some(Drag::Pan {
            start: local,
            pan: editor.pan,
        });
    }
    if inside && buttons.just_pressed(MouseButton::Left) {
        focus.clear();
        start_drag(&mut editor, local);
    }
    if let Some(drag) = editor.drag {
        drag_to(&mut editor, drag, local);
        if buttons.just_released(MouseButton::Left) || buttons.just_released(MouseButton::Middle) {
            editor.document.finish_gesture();
            editor.drag = None;
            editor.refresh();
        }
    }
}

fn start_drag(editor: &mut Editor, local: Vec2) {
    if editor.token_screen {
        return;
    }
    let point = (local - editor.pan) / editor.zoom;
    if let Some(p) = editor.properties() {
        if matches!(editor.target(), Some(Target::Origin(_)))
            && ((point.x >= p.bounds.x
                && point.x <= p.bounds.x + p.bounds.w
                && point.y >= p.bounds.y
                && point.y <= p.bounds.y + p.bounds.h)
                || (point - Vec2::new(p.bounds.x, p.bounds.y))
                    .abs()
                    .max_element()
                    * editor.zoom
                    <= 9.0)
        {
            editor.document.begin_gesture();
            editor.drag = Some(Drag::Move {
                start: point,
                properties: p,
            });
            return;
        }
        if let Some((x, y)) = p.pivot {
            let pivot = Vec2::new(p.bounds.x + x, p.bounds.y + y);
            if (point - pivot).length() * editor.zoom <= 9.0 {
                editor.document.begin_gesture();
                editor.drag = Some(Drag::Pivot { properties: p });
                return;
            }
        }
        if p.angle.is_some() || editor.indicator() {
            let handle = Vec2::new(p.bounds.x, p.bounds.y) - Vec2::splat(13.0 / editor.zoom);
            if (point - handle).abs().max_element() * editor.zoom <= 12.0 {
                let center = rotation_center(p);
                let vector = point - center;
                editor.document.begin_gesture();
                editor.drag = Some(Drag::Rotate {
                    last: vector.y.atan2(vector.x),
                    turn: p.angle.unwrap_or(editor.preview_turn),
                    properties: p,
                });
                return;
            }
        }
        let corner = Vec2::new(p.bounds.x + p.bounds.w, p.bounds.y + p.bounds.h);
        if !matches!(editor.target(), Some(Target::Origin(_)))
            && (point - corner).abs().max_element() * editor.zoom <= 9.0
        {
            editor.document.begin_gesture();
            editor.drag = Some(Drag::Resize {
                start: point,
                properties: p,
            });
            return;
        }
    }
    if let Some(plate) = editor.document.skin.plates.get(editor.board) {
        // Prefer small spaces over overlapping dials and supply areas.
        let picked = targets(plate)
            .iter()
            .enumerate()
            .filter_map(|(index, target)| {
                let mut p = editor.target_properties(*target)?;
                if matches!(target, Target::Origin(_))
                    && index != editor.selected
                    && !editor.show_all
                {
                    p.bounds.w = 8.0 / editor.zoom;
                    p.bounds.h = 8.0 / editor.zoom;
                }
                let b = p.bounds;
                (point.x >= b.x && point.x <= b.x + b.w && point.y >= b.y && point.y <= b.y + b.h)
                    .then_some((index, p))
            })
            .min_by(|(_, a), (_, b)| {
                (a.bounds.w * a.bounds.h).total_cmp(&(b.bounds.w * b.bounds.h))
            });
        if let Some((index, p)) = picked {
            if editor.selected != index {
                editor.selected = index;
                editor.selection_changed();
            }
            editor.page = index / PAGE;
            editor.document.begin_gesture();
            editor.drag = Some(Drag::Move {
                start: point,
                properties: p,
            });
            editor.refresh();
        }
    }
}

fn drag_to(editor: &mut Editor, drag: Drag, local: Vec2) {
    let point = (local - editor.pan) / editor.zoom;
    if let Drag::Rotate {
        last,
        turn,
        mut properties,
    } = drag
    {
        let vector = point - rotation_center(properties);
        if vector.length_squared() < 0.0001 {
            return;
        }
        let angle = vector.y.atan2(vector.x);
        let delta = (angle - last).to_degrees();
        let turn = wrap_rotation(turn + (delta + 180.0).rem_euclid(360.0) - 180.0);
        editor.drag = Some(Drag::Rotate {
            last: angle,
            turn,
            properties,
        });
        if properties.angle.is_some() {
            properties.angle = Some(editor.snap(turn));
            editor.change(properties);
        } else {
            editor.preview_turn = wrap_rotation(editor.snap(turn));
            editor.canvas_dirty = true;
        }
        return;
    }
    if let Drag::Pivot { mut properties } = drag {
        properties.pivot = Some((
            editor.snap(point.x - properties.bounds.x),
            editor.snap(point.y - properties.bounds.y),
        ));
        editor.change(properties);
        return;
    }
    if let Drag::Pan { start, pan } = drag {
        editor.pan = pan + local - start;
        editor.canvas_dirty = true;
        return;
    }
    let (start, mut p, resize) = match drag {
        Drag::Move { start, properties } => (start, properties, false),
        Drag::Resize { start, properties } => (start, properties, true),
        Drag::Pan { .. } | Drag::Rotate { .. } | Drag::Pivot { .. } => return,
    };
    let delta = (local - editor.pan) / editor.zoom - start;
    if delta.length_squared() < 0.0001 {
        return;
    }
    if resize {
        let minimum = if editor.fine_tuning { 0.01 } else { 1.0 };
        p.bounds.w = editor.snap(p.bounds.w + delta.x).max(minimum);
        p.bounds.h = editor.snap(p.bounds.h + delta.y).max(minimum);
    } else {
        p.bounds.x = editor.snap(p.bounds.x + delta.x);
        p.bounds.y = editor.snap(p.bounds.y + delta.y);
    }

    if editor.properties() != Some(p) {
        editor.change(p);
    }
}

fn rotation_center(p: Properties) -> Vec2 {
    let (x, y) = p.pivot.unwrap_or((p.bounds.w / 2.0, p.bounds.h / 2.0));
    Vec2::new(p.bounds.x + x, p.bounds.y + y)
}

fn keyboard(keys: &ButtonInput<KeyCode>, repeats: &[KeyCode], editor: &mut Editor) {
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    if ctrl {
        if keys.just_pressed(KeyCode::KeyS) {
            editor.save();
            return;
        }
        if keys.just_pressed(KeyCode::KeyZ) {
            editor.document.undo();
            editor.refresh();
            return;
        }
        if keys.just_pressed(KeyCode::KeyY) {
            editor.document.redo();
            editor.refresh();
            return;
        }
    }
    if editor.token_screen {
        return;
    }
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let unit = if editor.fine_tuning {
        if shift { 1.0 } else { 0.1 }
    } else if shift {
        10.0
    } else {
        1.0
    };
    let pressed = |key| keys.just_pressed(key) || (keys.pressed(key) && repeats.contains(&key));
    let x = if pressed(KeyCode::ArrowRight) {
        unit
    } else if pressed(KeyCode::ArrowLeft) {
        -unit
    } else {
        0.0
    };
    let y = if pressed(KeyCode::ArrowDown) {
        unit
    } else if pressed(KeyCode::ArrowUp) {
        -unit
    } else {
        0.0
    };
    let angle = if !ctrl && pressed(KeyCode::KeyE) {
        unit
    } else if !ctrl && pressed(KeyCode::KeyQ) {
        -unit
    } else {
        0.0
    };
    if (x != 0.0 || y != 0.0 || angle != 0.0)
        && let Some(mut p) = editor.properties()
    {
        if ctrl && matches!(editor.target(), Some(Target::Origin(_))) {
            "Resize module boards using Game scale on their own board screen."
                .clone_into(&mut editor.message);
            return;
        }
        if ctrl {
            if x != 0.0 {
                p.bounds.w = editor.snap(p.bounds.w + x);
            }
            if y != 0.0 {
                p.bounds.h = editor.snap(p.bounds.h + y);
            }
        } else {
            if x != 0.0 {
                p.bounds.x = editor.snap(p.bounds.x + x);
            }
            if y != 0.0 {
                p.bounds.y = editor.snap(p.bounds.y + y);
            }
        }
        if angle != 0.0 {
            if let Some(turn) = p.angle {
                p.angle = Some(editor.snap(turn + angle));
            } else if editor.indicator() {
                editor.preview_turn = wrap_rotation(
                    editor.preview_turn
                        + angle.signum() * editor.preview_step() * if shift { 10.0 } else { 1.0 },
                );
            }
        }
        if x != 0.0 || y != 0.0 || p.angle.is_some() {
            editor.change(p);
        }
        editor.refresh();
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "Bevy system parameters are passed by value"
)]
fn status(editor: Res<Editor>, mut lines: Query<&mut Text, With<Status>>) {
    if let Ok(mut text) = lines.single_mut() {
        **text = format!(
            "{}{}\n{}\nZoom {:.0}% - drag/resize edits use unscaled board coordinates. Images and gameplay data are never written.",
            editor.document.path.display(),
            if editor.document.dirty() {
                " * UNSAVED"
            } else {
                ""
            },
            editor.message,
            editor.zoom * 100.0,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::art::Anchor;

    #[test]
    fn pointer_edits_use_reference_coordinates_at_any_zoom() -> Result<(), String> {
        let document = Document::open(Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/board-geometry.ron"
        )))?;
        let mut editor = Editor::new(document, String::new());
        editor.fine_tuning = true;
        editor.zoom = 2.0;
        editor.pan = Vec2::new(35.0, 70.0);
        let before = editor.properties().ok_or("missing selection")?;
        let start = Vec2::new(before.bounds.x + 10.0, before.bounds.y + 10.0);
        editor.document.begin_gesture();
        drag_to(
            &mut editor,
            Drag::Move {
                start,
                properties: before,
            },
            editor_pan_point(start + Vec2::new(3.0, 4.0)),
        );
        let moved = editor.properties().ok_or("missing selection")?;
        assert_eq!(moved.bounds.x, before.bounds.x + 3.0);
        assert_eq!(moved.bounds.y, before.bounds.y + 4.0);
        editor.document.finish_gesture();
        editor.document.undo();
        assert_eq!(editor.properties(), Some(before));
        let corner = Vec2::new(
            before.bounds.x + before.bounds.w,
            before.bounds.y + before.bounds.h,
        );
        start_drag(&mut editor, editor_pan_point(corner));
        assert!(matches!(editor.drag, Some(Drag::Resize { .. })));
        let drag = editor.drag.ok_or("missing resize")?;
        drag_to(
            &mut editor,
            drag,
            editor_pan_point(corner + Vec2::new(5.0, 6.0)),
        );
        let resized = editor.properties().ok_or("missing selection")?;
        assert_eq!(resized.bounds.w, before.bounds.w + 5.0);
        assert_eq!(resized.bounds.h, before.bounds.h + 6.0);
        Ok(())
    }

    fn editor_pan_point(point: Vec2) -> Vec2 {
        Vec2::new(35.0, 70.0) + point * 2.0
    }

    fn test_editor() -> Result<Editor, String> {
        Ok(Editor::new(
            Document::open(Path::new(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/board-geometry.ron"
            )))?,
            String::new(),
        ))
    }

    fn select(editor: &mut Editor, target: Target) -> Result<(), String> {
        let plate = editor
            .document
            .skin
            .plates
            .get(editor.board)
            .ok_or("missing board")?;
        editor.selected = targets(plate)
            .iter()
            .position(|t| *t == target)
            .ok_or("missing target")?;
        editor.selection_changed();
        Ok(())
    }

    #[test]
    fn show_all_elements_follows_board_screens_without_editing_the_skin() -> Result<(), String> {
        let mut editor = test_editor()?;
        editor.samples = false;
        editor.viewport = Vec2::new(800.0, 700.0);
        let count = editor.document.skin.plates.len();
        let mut app = App::new();
        app.insert_resource(editor)
            .init_resource::<InputFocus>()
            .add_message::<AppExit>()
            .add_observer(activate);
        let toggle = app.world_mut().spawn(Action::AllElements).id();
        let next = app.world_mut().spawn(Action::Board(1)).id();
        app.world_mut().trigger(Activate { entity: toggle });
        for _ in 0..count {
            for expected in [false, true] {
                {
                    let mut editor = app.world_mut().resource_mut::<Editor>();
                    editor.zoom = 2.5;
                    editor.pan = Vec2::new(-123.0, 87.0);
                }
                app.world_mut().trigger(Activate { entity: toggle });
                let editor = app.world().resource::<Editor>();
                assert_eq!(editor.show_all, expected);
                assert_eq!(editor.zoom, 2.5);
                assert_eq!(editor.pan, Vec2::new(-123.0, 87.0));
            }
            let editor = app.world().resource::<Editor>();
            assert!(editor.show_all);
            assert!(!editor.samples);
            assert!(!editor.document.dirty());
            app.world_mut().trigger(Activate { entity: next });
        }
        assert_eq!(app.world().resource::<Editor>().board, 0);
        app.world_mut().trigger(Activate { entity: toggle });
        let editor = app.world().resource::<Editor>();
        assert!(!editor.show_all);
        assert!(!editor.samples);
        assert!(editor.chrome_dirty && editor.canvas_dirty);
        assert!(!editor.document.dirty());
        Ok(())
    }

    fn rendered_module_previews(editor: &Editor) -> usize {
        let mut world = World::new();
        let parent = world.spawn_empty().id();
        let mut queue = bevy::ecs::world::CommandQueue::default();
        let art = SkinArt::new(
            Skin::default(),
            Path::new(""),
            &mut Assets::<Image>::default(),
        );
        draw_canvas(&mut Commands::new(&mut queue, &world), parent, editor, &art);
        queue.apply(&mut world);
        world
            .query::<&Text>()
            .iter(&world)
            .filter(|text| text.0 == "Module board image missing")
            .count()
    }

    #[test]
    fn token_screen_applies_fractional_scales_with_enter_reset_and_keyboard_undo()
    -> Result<(), String> {
        let mut editor = test_editor()?;
        editor.token_screen = true;
        editor.zoom = 2.5;
        editor.pan = Vec2::new(30.0, -40.0);
        let plates = editor.document.skin.plates.clone();
        let mut app = App::new();
        app.insert_resource(editor)
            .init_resource::<InputFocus>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_message::<AppExit>()
            .add_systems(Update, apply_on_enter)
            .add_observer(activate);
        let field = app
            .world_mut()
            .spawn((Field::TokenScale, EditableText::new("1.54545")))
            .id();
        let apply = app.world_mut().spawn(Action::TokenScale).id();
        let reset = app.world_mut().spawn(Action::TokenReset).id();
        app.insert_resource(InputFocus::from_entity(field));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);
        app.update();
        {
            let editor = app.world().resource::<Editor>();
            assert_eq!(editor.value(Field::TokenScale), Some(1.54545));
            assert_eq!(editor.zoom, 2.5);
            assert_eq!(editor.pan, Vec2::new(30.0, -40.0));
            assert_eq!(editor.document.skin.plates, plates);
        }
        app.world_mut()
            .entity_mut(field)
            .insert(EditableText::new("0"));
        app.world_mut().trigger(Activate { entity: apply });
        assert!(
            app.world()
                .resource::<Editor>()
                .message
                .starts_with("Not applied:")
        );
        assert_eq!(
            app.world().resource::<Editor>().value(Field::TokenScale),
            Some(1.54545)
        );
        assert_eq!(
            app.world()
                .get::<EditableText>(field)
                .ok_or("input")?
                .value()
                .to_string(),
            "1.54545"
        );
        app.world_mut().trigger(Activate { entity: reset });
        assert_eq!(
            app.world().resource::<Editor>().value(Field::TokenScale),
            Some(1.0)
        );
        let mut keys = ButtonInput::default();
        keys.press(KeyCode::ControlLeft);
        keys.press(KeyCode::KeyZ);
        keyboard(&keys, &[], &mut app.world_mut().resource_mut::<Editor>());
        assert_eq!(
            app.world().resource::<Editor>().value(Field::TokenScale),
            Some(1.54545)
        );
        Ok(())
    }

    #[test]
    fn board_previews_and_token_screen_share_scale_without_changing_base_geometry()
    -> Result<(), String> {
        let mut editor = test_editor()?;
        editor.board = editor
            .document
            .skin
            .plates
            .iter()
            .position(|p| p.board == Board::Trainee)
            .ok_or("Trainee")?;
        let plate = editor
            .document
            .skin
            .plates
            .get_mut(editor.board)
            .ok_or("plate")?;
        let index = plate
            .anchors
            .iter()
            .position(|(a, _)| matches!(a, Anchor::ModuleCell(ModuleTag::Trainee, _)))
            .ok_or("token")?;
        plate.anchors.get_mut(index).ok_or("token")?.1 = (10.0, 20.0, 55.0, 55.0);
        select(&mut editor, Target::Anchor(index))?;
        editor
            .document
            .token_scale(TokenKind::Trainee, 85.0 / 55.0)?;
        let target = editor.target().ok_or("target")?;
        let p = editor.properties().ok_or("properties")?;
        let drawn = editor.sample_bounds(target, p);
        assert!((drawn.w - 85.0).abs() < 0.001);
        assert!((drawn.h - 85.0).abs() < 0.001);
        assert!((drawn.x + 5.0).abs() < 0.001);
        assert!((drawn.y - 5.0).abs() < 0.001);
        assert_eq!(editor.properties(), Some(p));
        assert_eq!(editor.value(Field::TokenScale), Some(85.0 / 55.0));
        editor.token_screen = true;
        assert_eq!(editor.value(Field::TokenScale), Some(85.0 / 55.0));
        let mut app = App::new();
        app.insert_resource(editor).add_systems(
            Startup,
            |mut commands: Commands, editor: Res<Editor>| {
                chrome(&mut commands, &editor);
            },
        );
        app.update();
        let world = app.world_mut();
        let fields: Vec<_> = world.query::<&Field>().iter(world).copied().collect();
        assert_eq!(fields, [Field::TokenScale]);
        let actions: Vec<_> = world.query::<&Action>().iter(world).copied().collect();
        assert!(actions.contains(&Action::Token(TokenKind::FuelLeak)));
        assert!(actions.contains(&Action::TokenReset));
        assert!(actions.contains(&Action::Tokens));
        Ok(())
    }

    #[test]
    fn alarm_previews_flip_together_and_reshuffle_without_editing_geometry() -> Result<(), String> {
        let mut editor = test_editor()?;
        editor.board = editor
            .document
            .skin
            .plates
            .iter()
            .position(|plate| plate.board == Board::Faults)
            .ok_or("Faults")?;
        let plate = editor
            .document
            .skin
            .plates
            .get(editor.board)
            .ok_or("plate")?;
        let cells: Vec<_> = targets(plate)
            .into_iter()
            .filter(|target| target.art(plate) == Some(ArtKey::Fault(None)))
            .collect();
        assert_eq!(cells.len(), FaultId::ALL.len());
        for cell in &cells {
            assert_eq!(editor.sample_art(*cell), Some(ArtKey::Fault(None)));
        }
        editor.zoom = 2.5;
        editor.pan = Vec2::new(-123.0, 87.0);
        let mut app = App::new();
        app.insert_resource(editor)
            .init_resource::<InputFocus>()
            .add_message::<AppExit>()
            .add_observer(activate);
        let flip = app.world_mut().spawn(Action::FlipFaults).id();
        let mut previous = FaultId::ALL;
        for cycle in 0..8 {
            app.world_mut().resource_mut::<Editor>().show_all = cycle % 2 == 0;
            app.world_mut().trigger(Activate { entity: flip });
            {
                let mut editor = app.world_mut().resource_mut::<Editor>();
                assert!(editor.faults_face_up);
                assert_ne!(editor.fault_order, previous);
                let mut sorted = editor.fault_order;
                sorted.sort();
                assert_eq!(sorted, FaultId::ALL);
                let revealed = editor.fault_order;
                for (cell, fault) in cells.iter().zip(revealed) {
                    select(&mut editor, *cell)?;
                    assert_eq!(editor.sample_art(*cell), Some(ArtKey::Fault(Some(fault))));
                    assert_eq!(editor.fault_order, revealed);
                }
                previous = editor.fault_order;
                assert_eq!(
                    editor.sample_art(Target::FaultSlot(0)),
                    Some(ArtKey::Die(glide_path_rules::Seat::Captain, 2))
                );
            }
            app.world_mut().trigger(Activate { entity: flip });
            let editor = app.world().resource::<Editor>();
            assert!(!editor.faults_face_up);
            assert_eq!(editor.fault_order, previous);
            for cell in &cells {
                assert_eq!(editor.sample_art(*cell), Some(ArtKey::Fault(None)));
            }
            assert_eq!(editor.zoom, 2.5);
            assert_eq!(editor.pan, Vec2::new(-123.0, 87.0));
            assert!(!editor.document.dirty());
        }
        Ok(())
    }

    #[test]
    fn show_all_elements_draws_fits_and_picks_unselected_module_previews() -> Result<(), String> {
        use crate::ui::art::Board;
        let mut editor = test_editor()?;
        editor.samples = false;
        editor.viewport = Vec2::new(800.0, 700.0);
        for plate in &mut editor.document.skin.plates {
            if plate.board != Board::Main {
                plate.scale = 0.4;
            }
        }
        let original = editor.document.skin.clone();
        assert_eq!(rendered_module_previews(&editor), 0);
        editor.show_all = true;
        editor.fit();
        assert_eq!(rendered_module_previews(&editor), Board::MODULES.len());
        for board in Board::MODULES {
            let p = editor
                .target_properties(Target::Origin(board))
                .ok_or("origin")?;
            let top_left = editor.pan + Vec2::new(p.bounds.x, p.bounds.y) * editor.zoom;
            let bottom_right = top_left + Vec2::new(p.bounds.w, p.bounds.h) * editor.zoom;
            assert!(top_left.min_element() >= 0.0, "{board:?}");
            assert!(bottom_right.x <= editor.viewport.x, "{board:?}");
            assert!(bottom_right.y <= editor.viewport.y, "{board:?}");
        }
        let fuel = editor
            .target_properties(Target::Origin(Board::Fuel))
            .ok_or("Fuel")?
            .bounds;
        let point =
            editor.pan + Vec2::new(fuel.x + fuel.w / 2.0, fuel.y + fuel.h / 2.0) * editor.zoom;
        start_drag(&mut editor, point);
        assert_eq!(editor.target(), Some(Target::Origin(Board::Fuel)));
        assert!(matches!(editor.drag, Some(Drag::Move { .. })));
        assert_eq!(editor.document.skin, original);
        Ok(())
    }

    #[test]
    fn pointer_snaps_moves_resizes_and_rotations_without_clamping_to_board() -> Result<(), String> {
        let mut editor = test_editor()?;
        editor.zoom = 1.0;
        editor.pan = Vec2::ZERO;
        select(&mut editor, Target::Marker(0, 0))?;
        let before = editor.properties().ok_or("missing marker")?;
        let start = Vec2::new(before.bounds.x, before.bounds.y);
        editor.document.begin_gesture();
        drag_to(
            &mut editor,
            Drag::Move {
                start,
                properties: before,
            },
            Vec2::new(-10.4, -20.7),
        );
        let moved = editor.properties().ok_or("missing marker")?;
        assert_eq!((moved.bounds.x, moved.bounds.y), (-10.0, -21.0));
        drag_to(
            &mut editor,
            Drag::Resize {
                start: Vec2::ZERO,
                properties: moved,
            },
            Vec2::new(3.7, 4.2),
        );
        let resized = editor.properties().ok_or("missing marker")?;
        assert_eq!((resized.bounds.w, resized.bounds.h), (22.0, 30.0));
        editor.document.finish_gesture();
        let handle = Vec2::new(resized.bounds.x - 12.0, resized.bounds.y - 12.0);
        start_drag(&mut editor, handle);
        let drag = editor.drag.ok_or("missing rotation drag")?;
        let Drag::Rotate { last, .. } = drag else {
            return Err("rotation handle did not start rotation".into());
        };
        let angle = last + 20.4_f32.to_radians();
        let point = rotation_center(resized) + Vec2::new(angle.cos(), angle.sin()) * 100.0;
        drag_to(&mut editor, drag, point);
        assert_eq!(
            editor.properties().ok_or("missing marker")?.angle,
            Some(20.0)
        );
        editor.document.finish_gesture();
        editor.document.undo();
        assert_eq!(editor.properties(), Some(resized));
        editor.document.undo();
        assert_eq!(editor.properties(), Some(before));
        Ok(())
    }

    #[test]
    fn indicators_use_local_draggable_pivots_and_configurable_preview_rotation()
    -> Result<(), String> {
        let mut editor = test_editor()?;
        let axis = editor
            .document
            .skin
            .plates
            .first()
            .ok_or("missing board")?
            .anchors
            .iter()
            .position(|(a, _)| *a == Anchor::Axis)
            .ok_or("missing axis")?;
        select(&mut editor, Target::Anchor(axis))?;
        let mut p = editor.properties().ok_or("missing axis")?;
        p.pivot = Some((10.0, 20.0));
        editor.change(p);
        editor.zoom = 1.0;
        editor.pan = Vec2::ZERO;
        start_drag(&mut editor, rotation_center(p));
        let drag = editor.drag.ok_or("missing pivot drag")?;
        assert!(matches!(drag, Drag::Pivot { .. }));
        drag_to(
            &mut editor,
            drag,
            Vec2::new(p.bounds.x - 4.4, p.bounds.y + p.bounds.h + 10.2),
        );
        assert_eq!(
            editor.properties().ok_or("missing pivot")?.pivot,
            Some((-4.0, p.bounds.h + 10.0))
        );
        editor.document.finish_gesture();
        let mut keys = ButtonInput::default();
        keys.press(KeyCode::KeyE);
        keyboard(&keys, &[], &mut editor);
        assert_eq!(editor.preview_turn, 25.0);
        keys.reset_all();
        keys.press(KeyCode::KeyQ);
        keyboard(&keys, &[], &mut editor);
        assert_eq!(editor.preview_turn, 0.0);
        let mut app = App::new();
        app.insert_resource(editor)
            .init_resource::<InputFocus>()
            .add_message::<AppExit>()
            .add_observer(activate);
        for action in [
            Action::PreviewTurn(-1),
            Action::PreviewTurn(1),
            Action::CustomPivot,
            Action::PreviewReset,
        ] {
            let entity = app.world_mut().spawn(action).id();
            app.world_mut().trigger(Activate { entity });
            let editor = app.world().resource::<Editor>();
            match action {
                Action::PreviewTurn(-1) => assert_eq!(editor.preview_turn, 335.0),
                Action::PreviewTurn(_) | Action::PreviewReset => {
                    assert_eq!(editor.preview_turn, 0.0);
                }
                Action::CustomPivot => {
                    let p = editor.properties().ok_or("missing axis")?;
                    assert_eq!(p.pivot, None);
                    assert_eq!(editor.sample_turn(p), 0.0);
                    assert_eq!(
                        rotation_center(p),
                        Vec2::new(p.bounds.x + p.bounds.w / 2.0, p.bounds.y + p.bounds.h / 2.0)
                    );
                }
                _ => return Err("unexpected action in preview test".into()),
            }
        }
        Ok(())
    }

    #[test]
    fn inspector_highlights_invalid_input_and_restores_accepted_values() -> Result<(), String> {
        let document = Document::open(Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/board-geometry.ron"
        )))?;
        let mut editor = Editor::new(document, String::new());
        editor.fine_tuning = true;
        let before = editor.properties().ok_or("missing selection")?;
        let mut app = App::new();
        app.insert_resource(editor)
            .init_resource::<InputFocus>()
            .add_message::<AppExit>()
            .add_systems(Update, validate_fields)
            .add_observer(activate);
        let x = app
            .world_mut()
            .spawn((
                Field::X,
                EditableText::new("130.125"),
                BorderColor::all(ACCENT),
            ))
            .id();
        for (field, value) in [
            (Field::Y, before.bounds.y),
            (Field::Width, before.bounds.w),
            (Field::Height, before.bounds.h),
        ] {
            app.world_mut()
                .spawn((field, EditableText::new(value.to_string())));
        }
        let apply = app.world_mut().spawn(Action::Apply).id();
        app.world_mut().trigger(Activate { entity: apply });
        let properties = app
            .world()
            .resource::<Editor>()
            .properties()
            .ok_or("missing selection")?;
        assert_eq!(properties.bounds.x, 130.125);
        assert_eq!(properties.bounds.y, before.bounds.y);
        assert!(app.world().resource::<Editor>().document.dirty());
        app.world_mut()
            .entity_mut(x)
            .insert(EditableText::new("not a number"));
        app.world_mut().resource_mut::<Editor>().chrome_dirty = false;
        app.update();
        assert_eq!(
            app.world().get::<BorderColor>(x),
            Some(&BorderColor::all(ERROR_COLOR))
        );
        app.world_mut().trigger(Activate { entity: apply });
        let editor = app.world().resource::<Editor>();
        assert_eq!(editor.properties(), Some(properties));
        assert!(editor.chrome_dirty);
        assert!(editor.message.starts_with("Not applied: X:"));
        assert_eq!(
            app.world()
                .get::<EditableText>(x)
                .ok_or("missing input")?
                .value()
                .to_string(),
            "130.125"
        );
        app.update();
        assert_eq!(app.world().resource::<Editor>().errors, Vec::new());
        Ok(())
    }

    #[test]
    #[ignore = "opens an editor window; set GLIDE_PATH_TEST_EDITOR to an isolated copied skin.ron"]
    fn skin_editor_acceptance_window() -> Result<(), Box<dyn std::error::Error>> {
        let path = std::env::var_os("GLIDE_PATH_TEST_EDITOR")
            .ok_or("GLIDE_PATH_TEST_EDITOR must point to an isolated skin.ron")?;
        run(Path::new(&path))
    }

    #[test]
    fn native_key_repeat_moves_held_keys_but_not_while_typing_or_after_release()
    -> Result<(), String> {
        use bevy::input::keyboard::Key;

        let mut editor = test_editor()?;
        select(&mut editor, Target::Marker(0, 0))?;
        let before = editor.properties().ok_or("missing marker")?;
        let mut app = App::new();
        app.insert_resource(editor)
            .init_resource::<InputFocus>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_message::<KeyboardInput>()
            .add_message::<MouseWheel>()
            .add_message::<WindowCloseRequested>()
            .add_message::<AppExit>()
            .add_systems(Update, input);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ArrowRight);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        let repeat = KeyboardInput {
            key_code: KeyCode::ArrowRight,
            logical_key: Key::ArrowRight,
            state: ButtonState::Pressed,
            text: None,
            repeat: true,
            window: Entity::PLACEHOLDER,
        };
        app.world_mut().write_message(repeat.clone());
        app.update();
        assert_eq!(
            app.world()
                .resource::<Editor>()
                .properties()
                .ok_or("marker")?
                .bounds
                .x,
            before.bounds.x + 2.0
        );
        app.update();
        assert_eq!(
            app.world()
                .resource::<Editor>()
                .properties()
                .ok_or("marker")?
                .bounds
                .x,
            before.bounds.x + 2.0
        );
        let field = app.world_mut().spawn(Field::X).id();
        app.insert_resource(InputFocus::from_entity(field));
        app.world_mut().write_message(repeat.clone());
        app.update();
        assert_eq!(
            app.world()
                .resource::<Editor>()
                .properties()
                .ok_or("marker")?
                .bounds
                .x,
            before.bounds.x + 2.0
        );
        app.world_mut().resource_mut::<InputFocus>().clear();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::ArrowRight);
        app.world_mut().write_message(repeat);
        app.update();
        assert_eq!(
            app.world()
                .resource::<Editor>()
                .properties()
                .ok_or("marker")?
                .bounds
                .x,
            before.bounds.x + 2.0
        );
        Ok(())
    }

    #[test]
    fn arrow_modifiers_move_or_resize_and_repeat_in_both_directions() -> Result<(), String> {
        for ctrl in [false, true] {
            for shift in [false, true] {
                for (key, dx, dy) in [
                    (KeyCode::ArrowRight, 1.0, 0.0),
                    (KeyCode::ArrowLeft, -1.0, 0.0),
                    (KeyCode::ArrowDown, 0.0, 1.0),
                    (KeyCode::ArrowUp, 0.0, -1.0),
                ] {
                    let mut editor = test_editor()?;
                    select(&mut editor, Target::Anchor(2))?;
                    let before = editor.properties().ok_or("space")?;
                    let mut keys = ButtonInput::default();
                    keys.press(key);
                    if ctrl {
                        keys.press(KeyCode::ControlLeft);
                    }
                    if shift {
                        keys.press(KeyCode::ShiftLeft);
                    }
                    keyboard(&keys, &[], &mut editor);
                    keys.clear();
                    keyboard(&keys, &[key], &mut editor);
                    let p = editor.properties().ok_or("space")?;
                    let steps = if shift { 20.0 } else { 2.0 };
                    let expected = if ctrl {
                        (
                            before.bounds.x,
                            before.bounds.y,
                            before.bounds.w + dx * steps,
                            before.bounds.h + dy * steps,
                        )
                    } else {
                        (
                            before.bounds.x + dx * steps,
                            before.bounds.y + dy * steps,
                            before.bounds.w,
                            before.bounds.h,
                        )
                    };
                    assert_eq!((p.bounds.x, p.bounds.y, p.bounds.w, p.bounds.h), expected);
                }
            }
        }
        Ok(())
    }

    #[test]
    fn arrow_shortcuts_preserve_fine_tuning_and_removed_resize_keys_are_inert() -> Result<(), String>
    {
        let mut editor = test_editor()?;
        select(&mut editor, Target::Marker(0, 0))?;
        let before = editor.properties().ok_or("marker")?;
        let mut keys = ButtonInput::default();
        for key in [KeyCode::KeyX, KeyCode::KeyY, KeyCode::KeyB] {
            keys.reset_all();
            keys.press(key);
            keyboard(&keys, &[], &mut editor);
            keys.clear();
            keyboard(&keys, &[key], &mut editor);
            assert_eq!(editor.properties(), Some(before));
        }
        editor.fine_tuning = true;
        keys.reset_all();
        keys.press(KeyCode::ArrowRight);
        keyboard(&keys, &[], &mut editor);
        let p = editor.properties().ok_or("marker")?;
        assert_eq!(p.bounds.x, before.bounds.x + 0.1);
        keys.reset_all();
        keys.press(KeyCode::ControlRight);
        keys.press(KeyCode::ShiftRight);
        keys.press(KeyCode::ArrowDown);
        keyboard(&keys, &[], &mut editor);
        let p = editor.properties().ok_or("marker")?;
        assert_eq!(p.bounds.h, before.bounds.h + 1.0);
        assert_eq!(p.bounds.y, before.bounds.y);
        keys.reset_all();
        keys.press(KeyCode::KeyE);
        keyboard(&keys, &[], &mut editor);
        keys.clear();
        keyboard(&keys, &[KeyCode::KeyE], &mut editor);
        assert_eq!(editor.properties().ok_or("marker")?.angle, Some(0.2));
        Ok(())
    }

    #[test]
    fn enter_applies_the_focused_group_and_preserves_validation() -> Result<(), String> {
        let mut editor = test_editor()?;
        let axis = editor
            .document
            .skin
            .plates
            .first()
            .ok_or("main")?
            .anchors
            .iter()
            .position(|(a, _)| *a == Anchor::Axis)
            .ok_or("axis")?;
        select(&mut editor, Target::Anchor(axis))?;
        editor.fine_tuning = true;
        let mut app = App::new();
        app.insert_resource(editor)
            .init_resource::<InputFocus>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_message::<AppExit>()
            .add_systems(Update, apply_on_enter)
            .add_observer(activate);
        let mut inputs = Vec::new();
        for field in [
            Field::X,
            Field::Y,
            Field::Width,
            Field::Height,
            Field::PivotX,
            Field::PivotY,
            Field::Step,
            Field::Scale,
        ] {
            let value = app
                .world()
                .resource::<Editor>()
                .value(field)
                .ok_or("field")?;
            inputs.push((
                field,
                app.world_mut()
                    .spawn((field, EditableText::new(value.to_string())))
                    .id(),
            ));
        }
        for action in [Action::Apply, Action::Scale] {
            app.world_mut().spawn(action);
        }
        for (field, text, key) in [
            (Field::X, "-12.25", KeyCode::Enter),
            (Field::Step, "27.5", KeyCode::NumpadEnter),
            (Field::Scale, "0.5", KeyCode::Enter),
            (Field::Y, "invalid", KeyCode::Enter),
        ] {
            let entity = inputs.iter().find(|(f, _)| *f == field).ok_or("input")?.1;
            app.world_mut()
                .entity_mut(entity)
                .insert(EditableText::new(text));
            app.insert_resource(InputFocus::from_entity(entity));
            {
                let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
                keys.reset_all();
                keys.press(key);
            }
            app.update();
            assert_eq!(app.world().resource::<InputFocus>().get(), None);
            let editor = app.world().resource::<Editor>();
            assert_eq!(editor.properties().ok_or("axis")?.bounds.x, -12.25);
            match field {
                Field::Step => {
                    assert_eq!(editor.preview_step(), 27.5);
                    assert_eq!(
                        editor
                            .document
                            .skin
                            .plates
                            .first()
                            .ok_or("main")?
                            .layout()
                            .axis_step,
                        27.5
                    );
                }
                Field::Scale => assert_eq!(editor.value(Field::Scale), Some(0.5)),
                Field::Y => {
                    assert!(editor.message.starts_with("Not applied: Y:"));
                    assert_eq!(
                        app.world()
                            .get::<EditableText>(entity)
                            .ok_or("input")?
                            .value()
                            .to_string(),
                        editor.value(Field::Y).ok_or("Y")?.to_string()
                    );
                }
                _ => {}
            }
        }
        Ok(())
    }

    #[test]
    fn indicator_inspector_only_authors_axis_step_and_keeps_preview_read_only() -> Result<(), String>
    {
        for (board, anchor, step) in [
            (Board::Main, Anchor::Axis, 25.0),
            (Board::Wind, Anchor::WindPlane, 18.0),
        ] {
            let mut editor = test_editor()?;
            editor.board = editor
                .document
                .skin
                .plates
                .iter()
                .position(|p| p.board == board)
                .ok_or("missing board")?;
            let index = editor
                .document
                .skin
                .plates
                .get(editor.board)
                .ok_or("board")?
                .anchors
                .iter()
                .position(|(a, _)| *a == anchor)
                .ok_or("indicator")?;
            select(&mut editor, Target::Anchor(index))?;
            assert_eq!(editor.preview_step(), step);
            let mut app = App::new();
            app.insert_resource(editor).add_systems(
                Startup,
                |mut commands: Commands, editor: Res<Editor>| {
                    chrome(&mut commands, &editor);
                },
            );
            app.update();
            let world = app.world_mut();
            let fields: Vec<_> = world.query::<&Field>().iter(world).copied().collect();
            assert_eq!(fields.contains(&Field::Step), board == Board::Main);
            assert!(
                world
                    .query::<(&Text, Option<&EditableText>)>()
                    .iter(world)
                    .any(|(text, editable)| text.0 == "Preview deg: 0" && editable.is_none())
            );
            let preview_buttons: Vec<_> = world
                .query::<&Action>()
                .iter(world)
                .filter(|action| matches!(action, Action::PreviewTurn(_) | Action::PreviewReset))
                .copied()
                .collect();
            assert_eq!(preview_buttons.len(), 3);
        }
        Ok(())
    }

    #[test]
    fn preview_buttons_and_held_rotation_shortcuts_wrap_in_both_directions() -> Result<(), String> {
        let mut editor = test_editor()?;
        let axis = editor
            .document
            .skin
            .plates
            .first()
            .ok_or("Main")?
            .anchors
            .iter()
            .position(|(a, _)| *a == Anchor::Axis)
            .ok_or("Axis")?;
        select(&mut editor, Target::Anchor(axis))?;
        let mut app = App::new();
        app.insert_resource(editor)
            .init_resource::<InputFocus>()
            .add_message::<AppExit>()
            .add_observer(activate);
        for (start, action, expected) in [
            (350.0, Action::PreviewTurn(1), 15.0),
            (0.0, Action::PreviewTurn(-1), 335.0),
            (335.0, Action::PreviewTurn(1), 0.0),
        ] {
            app.world_mut().resource_mut::<Editor>().preview_turn = start;
            let entity = app.world_mut().spawn(action).id();
            app.world_mut().trigger(Activate { entity });
            assert_eq!(app.world().resource::<Editor>().preview_turn, expected);
        }
        let mut editor = app.world_mut().resource_mut::<Editor>();
        let mut keys = ButtonInput::default();
        keys.press(KeyCode::KeyQ);
        keys.clear();
        keyboard(&keys, &[KeyCode::KeyQ], &mut editor);
        assert_eq!(editor.preview_turn, 335.0);
        select(&mut editor, Target::Marker(0, 0))?;
        keyboard(&keys, &[KeyCode::KeyQ], &mut editor);
        assert_eq!(editor.properties().ok_or("marker")?.angle, Some(359.0));
        keys.reset_all();
        keys.press(KeyCode::KeyE);
        keyboard(&keys, &[], &mut editor);
        assert_eq!(editor.properties().ok_or("marker")?.angle, Some(0.0));
        Ok(())
    }

    #[test]
    fn mouse_and_typed_marker_angles_wrap_after_snapping() -> Result<(), String> {
        let mut editor = test_editor()?;
        select(&mut editor, Target::Marker(0, 0))?;
        editor.zoom = 1.0;
        editor.pan = Vec2::ZERO;
        let p = editor.properties().ok_or("marker")?;
        for (start, delta, expected) in [
            (350.0, 20.0_f32, 10.0),
            (0.0, -20.0, 340.0),
            (359.0, 0.8, 0.0),
        ] {
            let angle = delta.to_radians();
            drag_to(
                &mut editor,
                Drag::Rotate {
                    last: 0.0,
                    turn: start,
                    properties: p,
                },
                rotation_center(p) + Vec2::new(angle.cos(), angle.sin()) * 100.0,
            );
            assert_eq!(editor.properties().ok_or("marker")?.angle, Some(expected));
        }
        for (text, expected) in [("-25", 335.0), ("720", 0.0), ("725", 5.0), ("359.9", 0.0)] {
            assert_eq!(
                field_value(&editor, &[(Field::Angle, text.into())], Field::Angle)?,
                expected
            );
        }
        editor.fine_tuning = true;
        assert_eq!(
            field_value(&editor, &[(Field::Angle, "-0.5".into())], Field::Angle)?,
            359.5
        );
        let axis = editor
            .document
            .skin
            .plates
            .first()
            .ok_or("Main")?
            .anchors
            .iter()
            .position(|(a, _)| *a == Anchor::Axis)
            .ok_or("Axis")?;
        select(&mut editor, Target::Anchor(axis))?;
        let p = editor.properties().ok_or("Axis")?;
        drag_to(
            &mut editor,
            Drag::Rotate {
                last: 0.0,
                turn: 350.0,
                properties: p,
            },
            rotation_center(p) + Vec2::new(0.0, 100.0),
        );
        assert_eq!(editor.preview_turn, 80.0);
        Ok(())
    }

    #[test]
    fn module_origin_previews_use_relative_game_scales_and_drag_without_resizing()
    -> Result<(), String> {
        use crate::ui::art::Board;
        let mut editor = test_editor()?;
        for board in Board::MODULES {
            editor
                .document
                .skin
                .plates
                .iter_mut()
                .find(|p| p.board == board)
                .ok_or("module")?
                .scale = 0.4;
            select(&mut editor, Target::Origin(board))?;
            let module = editor
                .document
                .skin
                .plates
                .iter()
                .find(|p| p.board == board)
                .ok_or("module")?;
            let before = editor.properties().ok_or("origin")?;
            assert!((before.bounds.w - module.width / 2.0).abs() < 0.0001);
            assert!((before.bounds.h - module.height / 2.0).abs() < 0.0001);
            editor.zoom = 2.0;
            editor.pan = Vec2::new(30.0, 40.0);
            let corner = Vec2::new(
                before.bounds.x + before.bounds.w,
                before.bounds.y + before.bounds.h,
            );
            start_drag(&mut editor, Vec2::new(30.0, 40.0) + corner * 2.0);
            assert!(matches!(editor.drag, Some(Drag::Move { .. })));
            editor.document.finish_gesture();
            editor.drag = None;
            let start = Vec2::new(before.bounds.x + 1.0, before.bounds.y + 1.0);
            let local = editor.pan + start * editor.zoom;
            start_drag(&mut editor, local);
            let drag = editor.drag.ok_or("move")?;
            assert!(matches!(drag, Drag::Move { .. }));
            let dest = editor.pan + (start + Vec2::new(-10.0, 20.0)) * editor.zoom;
            drag_to(&mut editor, drag, dest);
            editor.document.finish_gesture();
            editor.drag = None;
            let moved = editor.properties().ok_or("origin")?;
            assert_eq!(
                (moved.bounds.x, moved.bounds.y),
                (
                    (before.bounds.x - 10.0).round(),
                    (before.bounds.y + 20.0).round()
                )
            );
            let mut keys = ButtonInput::default();
            keys.press(KeyCode::ControlLeft);
            keys.press(KeyCode::ArrowRight);
            keyboard(&keys, &[], &mut editor);
            assert_eq!(editor.properties(), Some(moved));
            editor.document.undo();
        }
        Ok(())
    }

    #[test]
    fn origin_inspector_only_edits_xy_and_apply_persists_without_changing_scale()
    -> Result<(), String> {
        use crate::ui::art::Board;
        let mut editor = test_editor()?;
        select(&mut editor, Target::Origin(Board::Fuel))?;
        assert!(!editor.document.dirty());
        let mut app = App::new();
        app.insert_resource(editor)
            .init_resource::<InputFocus>()
            .add_message::<AppExit>()
            .add_observer(activate)
            .add_systems(Startup, |mut commands: Commands, editor: Res<Editor>| {
                chrome(&mut commands, &editor);
            });
        app.update();
        let world = app.world_mut();
        let fields: Vec<_> = world.query::<&Field>().iter(world).copied().collect();
        assert!(fields.contains(&Field::X) && fields.contains(&Field::Y));
        assert!(!fields.contains(&Field::Width) && !fields.contains(&Field::Height));
        for (field, mut text) in world.query::<(&Field, &mut EditableText)>().iter_mut(world) {
            if matches!(field, Field::X | Field::Y) {
                *text = EditableText::new("-200");
            }
        }
        let apply = world
            .query::<(Entity, &Action)>()
            .iter(world)
            .find(|(_, a)| **a == Action::Apply)
            .ok_or("Apply")?
            .0;
        world.trigger(Activate { entity: apply });
        let editor = world.resource::<Editor>();
        assert_eq!(
            editor
                .document
                .skin
                .plates
                .first()
                .ok_or("Main")?
                .layout()
                .get(Anchor::ModuleOrigin(Board::Fuel))
                .ok_or("origin")?
                .x,
            -160.0
        );
        assert_eq!(
            editor
                .document
                .skin
                .plates
                .iter()
                .find(|p| p.board == Board::Fuel)
                .ok_or("Fuel")?
                .scale,
            0.8
        );
        Ok(())
    }
}
