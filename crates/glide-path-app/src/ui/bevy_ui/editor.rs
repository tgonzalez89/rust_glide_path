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

use super::draw::SkinArt;
use super::widgets::text_box;
use super::{ACCENT, BACKGROUND, BUTTON, ERROR_COLOR, PANEL, TEXT_COLOR};
use crate::ui::art::ArtKey;
use crate::ui::skin::editor::{Document, Properties, Target, targets};
use crate::ui::skin::{SKIN_FILE, Skin};

const LEFT: f32 = 300.0;
const RIGHT: f32 = 300.0;
const TOP: f32 = 70.0;
const FOOT: f32 = 100.0;
const PAGE: usize = 12;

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
    PreviewTurn(i32),
    PreviewApply,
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
    PreviewAngle,
    PreviewStep,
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
    preview_turn: f32,
    preview_step: f32,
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
            preview_turn: 0.0,
            preview_step: 22.5,
            fine_tuning: false,
            inspector_scroll: 0.0,
            errors: Vec::new(),
            closing: false,
            message,
        }
    }

    fn target(&self) -> Option<Target> {
        targets(self.document.skin.plates.get(self.board)?)
            .get(self.selected)
            .copied()
    }

    fn properties(&self) -> Option<Properties> {
        self.target()?
            .properties(self.document.skin.plates.get(self.board)?)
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
        if let Some((target, plate)) = self.target().zip(self.document.skin.plates.get(self.board))
        {
            self.preview_step = target.preview_step(plate);
        }
        self.preview_turn = 0.0;
        self.inspector_scroll = 0.0;
        self.errors.clear();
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
        if field == Field::Scale {
            return self.document.skin.plates.get(self.board).map(|p| p.scale);
        }
        if field == Field::PreviewAngle {
            return self.indicator().then_some(self.preview_turn);
        }
        if field == Field::PreviewStep {
            return self.indicator().then_some(self.preview_step);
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
            Field::Scale | Field::PreviewAngle | Field::PreviewStep => return None,
        })
    }

    fn fit(&mut self) {
        if let Some(plate) = self.document.skin.plates.get(self.board) {
            let bounds = targets(plate)
                .iter()
                .enumerate()
                .filter_map(|(index, target)| target.properties(plate).map(|p| (index, p)))
                .fold(
                    crate::ui::layout::Rect::new(0.0, 0.0, plate.width, plate.height),
                    |bounds, (index, p)| {
                        let turn = if index == self.selected {
                            self.sample_turn(p)
                        } else {
                            p.angle.unwrap_or(0.0)
                        };
                        let bounds = bounds.union(p.bounds).union(p.bounds.turned(turn, p.pivot));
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
            self.zoom = ((self.viewport.x - 32.0) / bounds.w)
                .min((self.viewport.y - 32.0) / bounds.h)
                .max(0.01);
            self.pan = (self.viewport - Vec2::new(bounds.w, bounds.h) * self.zoom) / 2.0
                - Vec2::new(bounds.x, bounds.y) * self.zoom;
            self.canvas_dirty = true;
        }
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
            if editor.closing {
                bar.spawn(button(Action::Discard, "Discard & close"));
            }
        });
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
                property_field(inspector, editor, field, label, true);
            }
            if p.angle.is_some() {
                property_field(inspector, editor, Field::Angle, "Angle (CW)", true);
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
            inspector.spawn((ValidationMessage, text("", 12.0))).insert(TextColor(ERROR_COLOR));
            if target.supports_pivot(plate) {
                property_field(inspector, editor, Field::PreviewAngle, "Preview deg", true);
                property_field(inspector, editor, Field::PreviewStep, "Step deg", true);
                inspector.spawn(button(Action::PreviewApply, "Apply preview angle / step"));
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
            "Mouse wheel: zoom / scroll inspector\nMiddle drag: pan\nBottom-right handle: resize\nTop-left R handle: rotate\nArrows: move; Shift+arrows: move 10 steps\nCtrl+arrows: resize\nCtrl+Shift+arrows: resize 10 steps\nQ / E: rotate - / +; Shift: larger steps\nHold movement / rotation / resize keys to repeat\nEnter in a field: apply properties / preview / scale\nCtrl+Z / Ctrl+Y: undo / redo\nCtrl+S: save\n\nIndicator rotation is a preview; marker rotation is saved.",
            12.0,
        ));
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

fn draw_canvas(commands: &mut Commands, parent: Entity, editor: &Editor, art: &SkinArt) {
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
                for (index, target) in targets(plate).iter().enumerate() {
                    let Some(p) = target.properties(plate) else {
                        continue;
                    };
                    let b = p.bounds;
                    let position = editor.pan + Vec2::new(b.x, b.y) * zoom;
                    let selected = index == editor.selected;
                    let pivot = p.pivot.map_or(Vec2::ZERO, |(x, y)| {
                        Vec2::new(x - b.w / 2.0, y - b.h / 2.0) * zoom
                    });
                    if selected
                        && editor.samples
                        && let Some((image, _)) = target.art(plate).and_then(|key| art.image(key))
                    {
                        drawing.spawn((
                            placed(position.x, position.y, b.w * zoom, b.h * zoom),
                            ImageNode::new(image),
                            super::animate::resting(editor.sample_turn(p), pivot),
                        ));
                    }
                    let mut node = placed(position.x, position.y, b.w * zoom, b.h * zoom);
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
                                position.x + b.w * zoom - 5.0,
                                position.y + b.h * zoom - 5.0,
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
    if !matches!(
        field,
        Field::Scale | Field::PreviewAngle | Field::PreviewStep
    ) && editor.value(field) != Some(value)
    {
        value = editor.snap(value);
    }
    if matches!(
        field,
        Field::Width | Field::Height | Field::Scale | Field::PreviewStep
    ) && value <= 0.0
    {
        return Err(format!("{field:?} must be positive"));
    }
    Ok(value)
}

fn edited_properties(editor: &Editor, values: &[(Field, String)]) -> Result<Properties, String> {
    let mut p = editor.properties().ok_or("No selected space")?;
    p.bounds = crate::ui::layout::Rect::new(
        field_value(editor, values, Field::X)?,
        field_value(editor, values, Field::Y)?,
        field_value(editor, values, Field::Width)?,
        field_value(editor, values, Field::Height)?,
    );
    if p.angle.is_some() {
        p.angle = Some(field_value(editor, values, Field::Angle)?);
    }
    if p.pivot.is_some() {
        p.pivot = Some((
            field_value(editor, values, Field::PivotX)?,
            field_value(editor, values, Field::PivotY)?,
        ));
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
#[expect(
    clippy::too_many_lines,
    reason = "Editor actions share a single observer and refresh path"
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
        }
        Action::Page(direction) => {
            if let Some(plate) = editor.document.skin.plates.get(editor.board) {
                editor.page = cycle(editor.page, targets(plate).len().div_ceil(PAGE), direction);
            }
        }
        Action::Fit => editor.fit(),
        Action::Samples => editor.samples = !editor.samples,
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
            editor.preview_turn += if direction < 0 {
                -editor.preview_step
            } else {
                editor.preview_step
            }
        }
        Action::PreviewReset => editor.preview_turn = 0.0,
        Action::PreviewApply => {
            match field_value(&editor, &values, Field::PreviewAngle).and_then(|angle| {
                field_value(&editor, &values, Field::PreviewStep).map(|step| (angle, step))
            }) {
                Ok((angle, step)) => {
                    editor.preview_turn = angle;
                    editor.preview_step = step;
                }
                Err(error) => {
                    editor.message = format!("Not applied: {error}; restored preview values.");
                }
            }
        }
        Action::Undo => editor.document.undo(),
        Action::Redo => editor.document.redo(),
        Action::Save => editor.save(),
        Action::Close => editor.close(&mut exit),
        Action::Discard => {
            if editor.closing {
                exit.write(AppExit::Success);
            }
        }
        Action::Apply => match edited_properties(&editor, &values).and_then(|p| {
            let target = editor.target().ok_or("No selected space")?;
            let board = editor.board;
            editor.document.change(board, target, p)
        }) {
            Ok(()) => "Applied properties.".clone_into(&mut editor.message),
            Err(error) => {
                editor.message = format!("Not applied: {error}; restored last valid properties.");
            }
        },
        Action::Scale => {
            let board = editor.board;
            match field_value(&editor, &values, Field::Scale)
                .and_then(|scale| editor.document.scale(board, scale))
            {
                Ok(()) => {
                    "Applied game scale (canvas zoom is separate).".clone_into(&mut editor.message);
                }
                Err(error) => {
                    editor.message = format!("Not applied: {error}; restored game scale.");
                }
            }
        }
    }
    for (field, mut text) in &mut fields {
        if let Some(value) = editor.value(*field) {
            *text = EditableText::new(value.to_string());
        }
    }
    focus.clear();
    editor.refresh();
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
        Field::PreviewAngle | Field::PreviewStep => Action::PreviewApply,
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
    let point = (local - editor.pan) / editor.zoom;
    if let Some(p) = editor.properties() {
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
        if (point - corner).abs().max_element() * editor.zoom <= 9.0 {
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
                let p = target.properties(plate)?;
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
        let turn = turn + (delta + 180.0).rem_euclid(360.0) - 180.0;
        editor.drag = Some(Drag::Rotate {
            last: angle,
            turn,
            properties,
        });
        if properties.angle.is_some() {
            properties.angle = Some(editor.snap(turn));
            editor.change(properties);
        } else {
            editor.preview_turn = editor.snap(turn);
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
                editor.preview_turn +=
                    angle.signum() * editor.preview_step * if shift { 10.0 } else { 1.0 };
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
        assert_eq!(editor.preview_turn, 22.5);
        keys.reset_all();
        keys.press(KeyCode::KeyQ);
        keyboard(&keys, &[], &mut editor);
        assert_eq!(editor.preview_turn, 0.0);
        let mut app = App::new();
        app.insert_resource(editor)
            .init_resource::<InputFocus>()
            .add_message::<AppExit>()
            .add_observer(activate);
        for (field, text) in [(Field::PreviewAngle, "-36"), (Field::PreviewStep, "18")] {
            app.world_mut().spawn((field, EditableText::new(text)));
        }
        for action in [
            Action::PreviewApply,
            Action::PreviewTurn(1),
            Action::CustomPivot,
            Action::PreviewReset,
        ] {
            let entity = app.world_mut().spawn(action).id();
            app.world_mut().trigger(Activate { entity });
            let editor = app.world().resource::<Editor>();
            match action {
                Action::PreviewApply => assert_eq!(editor.preview_turn, -36.0),
                Action::PreviewTurn(_) => assert_eq!(editor.preview_turn, -18.0),
                Action::PreviewReset => assert_eq!(editor.preview_turn, 0.0),
                Action::CustomPivot => {
                    let p = editor.properties().ok_or("missing axis")?;
                    assert_eq!(p.pivot, None);
                    assert_eq!(editor.sample_turn(p), -18.0);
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
            Field::PreviewAngle,
            Field::PreviewStep,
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
        for action in [Action::Apply, Action::PreviewApply, Action::Scale] {
            app.world_mut().spawn(action);
        }
        for (field, text, key) in [
            (Field::X, "-12.25", KeyCode::Enter),
            (Field::PreviewAngle, "-36", KeyCode::NumpadEnter),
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
                Field::PreviewAngle => assert_eq!(editor.preview_turn, -36.0),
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
}
