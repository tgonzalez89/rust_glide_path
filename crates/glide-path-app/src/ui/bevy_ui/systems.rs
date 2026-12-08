//! The systems that move between phases and react to input.

use bevy::clipboard::Clipboard;
use bevy::input_focus::InputFocus;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::EditableText;
use bevy::ui_widgets::Activate;
use tabletop_core::choice::Picked;
use tabletop_menu::{ItemKind, MenuInput};
use tabletop_table::ShareInfo;

use super::draw::SkinArt;
use super::skins::{Skins, report};
use super::state::{
    Hint, HintText, MenuText, MessageText, Overlay, Phase, Playing, SaveName, Shared, State,
    StatusText, UiAction,
};
use super::widgets::HoverColors;
use crate::menu::{Field, Screen};

/// Apply and persist a changed skin choice before the screen is rebuilt.
#[expect(
    clippy::needless_pass_by_value,
    reason = "Bevy passes system parameters by value"
)]
pub(super) fn sync_skin_selection(
    shared: Res<Shared>,
    mut skins: ResMut<Skins>,
    mut art: ResMut<SkinArt>,
    mut images: ResMut<Assets<Image>>,
) {
    let Ok(mut state) = shared.0.lock() else {
        return;
    };
    if !state.skin_selection_dirty {
        return;
    }
    state.skin_selection_dirty = false;
    let selected = state.menu.spec().selected_skin().map(str::to_owned);
    let changed = selected.as_deref() != skins.selected();
    let mut diagnostics = Vec::new();
    if let Err(error) = skins.select(selected) {
        diagnostics.push(format!("{error}; skin selection may not be saved"));
    }
    if changed {
        let (new_art, errors) = skins.load_art(&mut images);
        diagnostics.extend(errors);
        *art = new_art;
        state.phase_id += 1;
    }
    report(&mut state.menu, &diagnostics);
}

/// Move between phases: setup progress and its end, game updates and the game's end.
#[expect(
    clippy::needless_pass_by_value,
    reason = "Bevy passes system parameters by value"
)]
pub(super) fn advance(shared: Res<Shared>) {
    let Ok(mut state) = shared.0.lock() else {
        return;
    };
    match &mut state.phase {
        Phase::Menu => {}
        Phase::Waiting(waiting) => {
            let mut changed = false;
            while let Some(text) = waiting.pending.progress() {
                waiting.progress.push(text);
                changed = true;
            }
            // Redraw to show the internet address once it is known.
            changed |= waiting.share.as_mut().is_some_and(ShareInfo::poll);
            let kind = waiting.kind;
            match waiting.pending.poll() {
                None => {
                    if changed {
                        state.phase_id += 1;
                    }
                }
                Some(Ok(Some(table))) => state.start_playing(table, kind),
                Some(Ok(None)) => state.set_phase(Phase::Menu),
                Some(Err(message)) => {
                    state.set_phase(Phase::Menu);
                    state.menu.set_message(Some(message));
                }
            }
        }
        Phase::Playing(playing) => {
            let was_over = playing.result.is_some();
            let changed = playing.update();
            let ended = (!was_over)
                .then(|| playing.result.clone().map(|result| (playing.kind, result)))
                .flatten();
            if changed {
                state.phase_id += 1;
            }
            if let Some((kind, result)) = ended {
                state.game_over(kind, result);
            }
        }
    }
}

/// Escape goes back one menu screen, opens or closes the in-game menu, or cancels the save
/// form.
#[expect(
    clippy::needless_pass_by_value,
    reason = "Bevy passes system parameters by value"
)]
pub(super) fn on_escape(keys: Res<ButtonInput<KeyCode>>, shared: Res<Shared>) {
    if !keys.just_pressed(KeyCode::Escape) {
        return;
    }
    let Ok(mut state) = shared.0.lock() else {
        return;
    };
    match &mut state.phase {
        Phase::Menu => {
            state.menu.handle(MenuInput::Back);
        }
        Phase::Waiting(_) => {}
        Phase::Playing(playing) => {
            match playing.overlay {
                Overlay::None if playing.result.is_none() => playing.open(Overlay::Menu),
                Overlay::Menu | Overlay::Save => playing.close(),
                Overlay::None | Overlay::Curtain(_) => return,
            }
            state.phase_id += 1;
        }
    }
}

/// Keep text boxes and the menu in step.
///
/// Valid text is stored as it is typed. Invalid text is left alone while the user is still
/// typing (for example "" just before typing a number); once the box loses focus (a click
/// elsewhere, or Enter) it is submitted, rejected with a message, and the screen is redrawn
/// with the previous value.
#[expect(
    clippy::needless_pass_by_value,
    reason = "Bevy passes system parameters by value"
)]
pub(super) fn sync_text_inputs(
    shared: Res<Shared>,
    keys: Res<ButtonInput<KeyCode>>,
    mut focus: ResMut<InputFocus>,
    inputs: Query<(Entity, &MenuText, &EditableText)>,
    mut editing: Local<Option<Entity>>,
) {
    let Ok(mut state) = shared.0.lock() else {
        return;
    };
    let is_text_box = |entity: Entity| inputs.contains(entity);
    if keys.just_pressed(KeyCode::Enter) && focus.get().is_some_and(is_text_box) {
        focus.clear();
    }

    let items = state.menu.items();
    let stored = |index: usize| match items.get(index).map(|item| &item.kind) {
        Some(ItemKind::Text { value, .. }) => Some(value.clone()),
        _ => None,
    };
    for (entity, MenuText(index), editable) in &inputs {
        let value = editable.value().to_string();
        if stored(*index).is_none_or(|current| current == value) {
            continue;
        }
        let left_the_box = *editing == Some(entity) && focus.get() != Some(entity);
        if left_the_box || state.menu.check_text(*index, &value).is_ok() {
            state.menu.handle(MenuInput::SetText {
                item: *index,
                value,
            });
        }
    }
    *editing = focus.get().filter(|&entity| is_text_box(entity));
}

/// A button was clicked (or activated with the keyboard).
#[expect(
    clippy::needless_pass_by_value,
    reason = "Bevy passes observer parameters by value"
)]
pub(super) fn on_activate(
    activate: On<Activate>,
    actions: Query<&UiAction>,
    save_names: Query<&EditableText, With<SaveName>>,
    shared: Res<Shared>,
    mut exit: MessageWriter<AppExit>,
    mut clipboard: ResMut<Clipboard>,
) {
    let Ok(action) = actions.get(activate.entity) else {
        return;
    };
    let Ok(mut state) = shared.0.lock() else {
        return;
    };
    match *action {
        UiAction::MenuItem(index) => {
            let skin_choice = matches!(
                state.menu.items().get(index).map(|item| &item.kind),
                Some(ItemKind::Choice {
                    field: Field::Skin,
                    ..
                })
            );
            menu_item(&mut state, MenuInput::Activate(index), &mut exit);
            state.skin_selection_dirty |= skin_choice;
        }
        UiAction::Choose { item, option } => {
            let skin_choice = matches!(
                state.menu.items().get(item).map(|item| &item.kind),
                Some(ItemKind::Choice { field: Field::Skin, options, .. }) if option < options.len()
            );
            menu_item(&mut state, MenuInput::Choose { item, option }, &mut exit);
            state.skin_selection_dirty |= skin_choice;
        }
        UiAction::CancelWaiting => {
            if let Phase::Waiting(waiting) = &state.phase {
                waiting.pending.cancel();
            }
            state.set_phase(Phase::Menu);
        }
        UiAction::StartNow => {
            if let Phase::Waiting(waiting) = &state.phase {
                waiting.pending.start_now();
            }
        }
        UiAction::Copy(ip) => {
            if let Err(error) = clipboard.set_text(ip.to_string()) {
                warn!("could not copy to the clipboard: {error}");
            } else if let Phase::Waiting(waiting) = &mut state.phase {
                waiting.copied = Some(ip);
                state.phase_id += 1;
            }
        }
        UiAction::Leave => state.leave_game(),
        UiAction::Save => {
            let name = save_names
                .iter()
                .next()
                .map_or_else(String::new, |text| text.value().to_string());
            if let Phase::Playing(playing) = &mut state.phase {
                let name = if name.trim().is_empty() {
                    playing.table.save_name()
                } else {
                    name.trim().to_owned()
                };
                playing.save(&name);
                state.phase_id += 1;
            }
        }
        other => {
            if let Phase::Playing(playing) = &mut state.phase {
                game_action(playing, other);
                state.phase_id += 1;
            }
        }
    }
}

/// A menu item: the after-game menu sits next to the cockpit; any other screen replaces it.
fn menu_item(state: &mut State, input: MenuInput, exit: &mut MessageWriter<AppExit>) {
    let action = state.menu.handle(input);
    if matches!(state.phase, Phase::Playing(_)) && state.menu.screen() != Screen::AfterGame {
        state.set_phase(Phase::Menu);
    }
    if let Some(action) = action {
        state.perform(action, exit);
    }
}

/// A button of the play screen.
fn game_action(playing: &mut Playing, action: UiAction) {
    match action {
        UiAction::Pick(index) => {
            if let Some(picked) = playing.flight.pick(index) {
                playing.choosing_focus = false;
                if let Picked::Action(action) = picked {
                    playing.flight.submit(&playing.table, action);
                }
            }
        }
        UiAction::StepBack => {
            if playing.choosing_focus {
                playing.choosing_focus = false;
            } else {
                playing.flight.back();
            }
        }
        UiAction::Confirm => {
            if let Some(action) = playing.flight.confirm() {
                playing.flight.submit(&playing.table, action);
            }
        }
        UiAction::HandedOver | UiAction::CloseOverlay => playing.close(),
        UiAction::SwitchPilot => {
            if playing.flight.switch_actor()
                && let Some(seat) = playing.flight.advance()
            {
                playing.open(Overlay::Curtain(seat));
            }
        }
        UiAction::OpenMenu => playing.open(Overlay::Menu),
        UiAction::OpenSave => playing.open(Overlay::Save),
        UiAction::ToggleDrawn => {
            playing.drawn = !playing.drawn;
            playing.choosing_focus = false;
        }
        UiAction::SelectFocus => {
            if playing.flight.choices().iter().any(
                |choice| matches!(choice.step(), glide_path_rules::Step::Focus(value) if *value != 0),
            ) {
                playing.choosing_focus = true;
            }
        }
        UiAction::ResetBoard => playing.board_view = super::play::BoardView::default(),
        UiAction::Mark(die) => {
            if let Some(at) = playing.marked.iter().position(|d| *d == die) {
                playing.marked.remove(at);
            } else {
                playing.marked.push(die);
            }
        }
        _ => playing.command(action),
    }
}

/// Show the menu's message (it changes while typing, without a rebuild).
#[expect(
    clippy::needless_pass_by_value,
    reason = "Bevy passes system parameters by value"
)]
pub(super) fn refresh_message(shared: Res<Shared>, mut texts: Query<&mut Text, With<MessageText>>) {
    let Ok(state) = shared.0.lock() else {
        return;
    };
    let message = state.menu.message().unwrap_or_default();
    for mut text in &mut texts {
        if text.0 != message {
            message.clone_into(&mut text.0);
        }
    }
}

/// Keep the game's status line current (the clock runs between updates).
#[expect(
    clippy::needless_pass_by_value,
    reason = "Bevy passes system parameters by value"
)]
pub(super) fn refresh_status(shared: Res<Shared>, mut texts: Query<&mut Text, With<StatusText>>) {
    let Ok(state) = shared.0.lock() else {
        return;
    };
    let Phase::Playing(playing) = &state.phase else {
        return;
    };
    let status = super::play::status_line(playing);
    for mut text in &mut texts {
        if text.0 != status {
            text.0.clone_from(&status);
        }
    }
}

/// Light up the button under the pointer.
pub(super) fn show_hover(
    mut buttons: Query<(&Hovered, &HoverColors, &mut BackgroundColor), Changed<Hovered>>,
) {
    for (hovered, colors, mut color) in &mut buttons {
        color.0 = if hovered.0 { colors.hover } else { colors.idle };
    }
}

/// The hint line shows what is under the pointer (the topmost hinted element), else the
/// guide.
pub(super) fn show_hint(hints: Query<(&Hint, &Hovered)>, mut lines: Query<(&HintText, &mut Text)>) {
    let hovered = hints
        .iter()
        .filter(|(hint, hovered)| hovered.0 && !hint.text.is_empty())
        .max_by_key(|(hint, _)| hint.order)
        .map(|(hint, _)| hint.text.as_str());
    for (line, mut text) in &mut lines {
        let want = hovered.unwrap_or(&line.guide);
        if text.0 != want {
            want.clone_into(&mut text.0);
        }
    }
}

/// Keys on the game screen: 1 to 9 pick that choice of the list, Backspace goes back a step,
/// Enter makes the only choice there is.
#[expect(
    clippy::needless_pass_by_value,
    reason = "Bevy passes system parameters by value"
)]
pub(super) fn game_keys(keys: Res<ButtonInput<KeyCode>>, shared: Res<Shared>) {
    const DIGITS: [KeyCode; 9] = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ];
    let digit = DIGITS.iter().position(|key| keys.just_pressed(*key));
    let back = keys.just_pressed(KeyCode::Backspace);
    let enter = keys.just_pressed(KeyCode::Enter);
    if digit.is_none() && !back && !enter {
        return;
    }
    let Ok(mut state) = shared.0.lock() else {
        return;
    };
    let Phase::Playing(playing) = &mut state.phase else {
        return;
    };
    if playing.overlay != Overlay::None || playing.result.is_some() {
        return;
    }
    let choices = playing.flight.choices();
    let visible = playing
        .drawn
        .then(|| super::play::drawn_choices(&choices, playing.choosing_focus));
    let action = if let Some(index) = digit {
        if let Some(visible) = &visible {
            let Some((action, _)) = visible.get(index) else {
                return;
            };
            *action
        } else {
            UiAction::Pick(index)
        }
    } else if back {
        UiAction::StepBack
    } else if let Some(visible) = &visible {
        if let [(action, _)] = visible.as_slice() {
            *action
        } else {
            return;
        }
    } else if choices.len() == 1 {
        UiAction::Pick(0)
    } else {
        return;
    };
    game_action(playing, action);
    state.phase_id += 1;
}

/// F2 switches the game screen between the drawn cockpit and the text one; F3 outlines the
/// anchors.
#[expect(
    clippy::needless_pass_by_value,
    reason = "Bevy passes system parameters by value"
)]
pub(super) fn toggle_drawn(keys: Res<ButtonInput<KeyCode>>, shared: Res<Shared>) {
    let Ok(mut state) = shared.0.lock() else {
        return;
    };
    if keys.just_pressed(KeyCode::F3) {
        state.show_anchors = !state.show_anchors;
        state.phase_id += 1;
    }
    if keys.just_pressed(KeyCode::F2)
        && let Phase::Playing(playing) = &mut state.phase
    {
        playing.drawn = !playing.drawn;
        playing.choosing_focus = false;
        state.phase_id += 1;
    }
}
