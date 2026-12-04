//! Reusable pieces of UI.

use bevy::input_focus::tab_navigation::TabIndex;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::{EditableText, TextCursorStyle, TextReadWriteMode};
use bevy::ui_widgets::{Button, TextInput};

use super::state::{MessageText, UiAction};
use super::{BUTTON, BUTTON_HOVER, DIM_TEXT, ERROR_COLOR, FIELD, SELECTION, TEXT_COLOR};

/// A button's colours, at rest and under the pointer.
#[derive(Component, Debug, Clone, Copy)]
pub(super) struct HoverColors {
    pub(super) idle: Color,
    pub(super) hover: Color,
}

/// The usual button colours.
const BUTTON_COLORS: HoverColors = HoverColors {
    idle: BUTTON,
    hover: BUTTON_HOVER,
};

/// Width of a menu row.
pub(super) const ROW_WIDTH: f32 = 760.0;
/// Width of the label column of a choice or text row.
const LABEL_WIDTH: f32 = 220.0;

pub(super) fn heading(text: String, size: f32) -> impl Bundle {
    (
        Text::new(text),
        TextFont::from_font_size(size),
        TextColor(TEXT_COLOR),
        TextLayout::justify(Justify::Center),
        Node {
            max_width: px(ROW_WIDTH),
            ..default()
        },
    )
}

/// Small grey text, left-aligned.
pub(super) fn note(text: String) -> impl Bundle {
    (
        Text::new(text),
        TextFont::from_font_size(16.0),
        TextColor(DIM_TEXT),
    )
}

/// A row label in the label column.
pub(super) fn label(text: String) -> impl Bundle {
    (
        Text::new(text),
        TextFont::from_font_size(19.0),
        TextColor(TEXT_COLOR),
        Node {
            width: px(LABEL_WIDTH),
            flex_shrink: 0.0,
            ..default()
        },
    )
}

/// A button of the given width with a centred label.
pub(super) fn button_sized(action: UiAction, text: String, width: Val) -> impl Bundle {
    button_with(action, text, width, Val::Auto)
}

fn button_with(action: UiAction, text: String, width: Val, max_width: Val) -> impl Bundle {
    (
        Button,
        Hovered::default(),
        BUTTON_COLORS,
        action,
        Node {
            width,
            max_width,
            min_height: px(42),
            padding: UiRect::axes(px(12), px(6)),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            border_radius: BorderRadius::all(px(8)),
            ..default()
        },
        BackgroundColor(BUTTON),
        children![(
            Text::new(text),
            TextFont::from_font_size(19.0),
            TextColor(TEXT_COLOR),
            TextLayout::justify(Justify::Center),
        )],
    )
}

/// A menu button: as wide as its column, up to the menu width.
pub(super) fn button(action: UiAction, text: String) -> impl Bundle {
    button_with(action, text, percent(100), px(ROW_WIDTH))
}

/// The line that shows the menu's message.
pub(super) fn message_text() -> impl Bundle {
    (
        MessageText,
        Text::new(""),
        TextFont::from_font_size(17.0),
        TextColor(ERROR_COLOR),
        TextLayout::justify(Justify::Center),
        Node {
            max_width: px(ROW_WIDTH),
            ..default()
        },
    )
}

/// A text box. Read-only boxes can still be selected and copied with Ctrl+C.
pub(super) fn text_box(value: String, mode: TextReadWriteMode) -> impl Bundle {
    (
        TextInput,
        // Clicks only focus entities with a tab index.
        TabIndex(0),
        EditableText::new(value),
        mode,
        // Without a cursor style, Bevy draws neither the cursor nor the selection.
        TextCursorStyle {
            color: TEXT_COLOR,
            selection_color: SELECTION,
            unfocused_selection_color: Color::NONE,
            selected_text_color: Some(Color::WHITE),
            selection_radius: 0.15,
        },
        TextFont::from_font_size(19.0),
        TextColor(TEXT_COLOR),
        Node {
            flex_grow: 1.0,
            // A fixed height keeps the box clickable even when empty.
            height: px(40),
            padding: UiRect::axes(px(8), px(8)),
            border_radius: BorderRadius::all(px(6)),
            ..default()
        },
        BackgroundColor(FIELD),
    )
}

/// A horizontal row of the menu width.
pub(super) fn row() -> impl Bundle {
    Node {
        width: percent(100),
        max_width: px(ROW_WIDTH),
        min_height: px(42),
        align_items: AlignItems::Center,
        column_gap: px(8),
        ..default()
    }
}
