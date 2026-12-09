//! Mouse navigation for the gameplay board and the choices panel.

use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use super::play::{
    AbilityScroll, BoardContent, BoardScale, BoardView, BoardViewport, ChoiceScroll, SideScroll,
};
use super::state::{Phase, Shared};

fn contains(node: &ComputedNode, transform: &UiGlobalTransform, cursor: Vec2) -> bool {
    let Some(inverse) = transform.try_inverse() else {
        return false;
    };
    let local = inverse.transform_point2(cursor);
    local.abs().cmple(node.size() / 2.0).all()
}

fn zoom_at(view: &mut BoardView, cursor: Vec2, amount: f32) {
    let zoom = (view.zoom * 1.12_f32.powf(amount.clamp(-10.0, 10.0))).clamp(0.25, 4.0);
    view.pan = cursor - (cursor - view.pan) * (zoom / view.zoom);
    view.zoom = zoom;
}

fn scroll_node(node: &ComputedNode, position: &mut ScrollPosition, scroll: f32) -> bool {
    let max = (node.content_size().y - node.size().y).max(0.0) * node.inverse_scale_factor();
    let next = (position.0.y - scroll * 36.0).clamp(0.0, max);
    let moved = (next - position.0.y).abs() > f32::EPSILON;
    position.0.y = next;
    moved
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "Bevy passes system parameters by value"
)]
#[expect(
    clippy::too_many_arguments,
    reason = "Board navigation needs the window, pointer, UI nodes and shared game state"
)]
#[expect(
    clippy::type_complexity,
    reason = "The nested scroll areas must be queried without overlapping mutable components"
)]
pub(super) fn board_input(
    windows: Query<&Window, With<PrimaryWindow>>,
    buttons: Res<ButtonInput<MouseButton>>,
    mut wheel: MessageReader<MouseWheel>,
    shared: Res<Shared>,
    viewport: Query<(&ComputedNode, &UiGlobalTransform, &BoardViewport)>,
    mut choices: Query<
        (&ComputedNode, &UiGlobalTransform, &mut ScrollPosition),
        (
            With<ChoiceScroll>,
            Without<SideScroll>,
            Without<AbilityScroll>,
        ),
    >,
    mut side: Query<
        (&ComputedNode, &UiGlobalTransform, &mut ScrollPosition),
        (
            With<SideScroll>,
            Without<ChoiceScroll>,
            Without<AbilityScroll>,
        ),
    >,
    mut abilities: Query<
        (&ComputedNode, &UiGlobalTransform, &mut ScrollPosition),
        (
            With<AbilityScroll>,
            Without<ChoiceScroll>,
            Without<SideScroll>,
        ),
    >,
    mut drag: Local<Option<Vec2>>,
) {
    let scroll: f32 = wheel
        .read()
        .map(|event| match event.unit {
            MouseScrollUnit::Line => event.y,
            MouseScrollUnit::Pixel => event.y / 36.0,
        })
        .sum();
    let Ok(window) = windows.single() else {
        *drag = None;
        return;
    };
    let Some(cursor) = window.cursor_position() else {
        *drag = None;
        return;
    };
    let physical = cursor * window.scale_factor();
    if scroll != 0.0
        && let Ok((node, transform, mut position)) = abilities.single_mut()
        && contains(node, transform, physical)
    {
        scroll_node(node, &mut position, scroll);
        return;
    }
    if scroll != 0.0
        && let Ok((side_node, side_transform, mut side_position)) = side.single_mut()
        && contains(side_node, side_transform, physical)
    {
        let mut consumed = false;
        if let Ok((node, transform, mut position)) = choices.single_mut()
            && contains(node, transform, physical)
        {
            consumed = scroll_node(node, &mut position, scroll);
        }
        if !consumed {
            scroll_node(side_node, &mut side_position, scroll);
        }
    }
    let Ok((node, transform, viewport)) = viewport.single() else {
        *drag = None;
        return;
    };
    let inside = contains(node, transform, physical);
    if buttons.just_pressed(MouseButton::Middle) && inside {
        *drag = Some(cursor);
    }
    if !buttons.pressed(MouseButton::Middle) {
        *drag = None;
    }
    if !inside && drag.is_none() {
        return;
    }
    let Ok(mut state) = shared.0.lock() else {
        return;
    };
    let Phase::Playing(playing) = &mut state.phase else {
        *drag = None;
        return;
    };
    let view = &mut playing.board_view;
    if inside && scroll != 0.0 && drag.is_none() {
        let centre = transform.affine().translation;
        let local = (physical - centre) * node.inverse_scale_factor()
            - Vec2::new(viewport.center_offset, 0.0);
        zoom_at(view, local, scroll);
    }
    if let Some(last) = *drag {
        view.pan += (cursor - last) * window.scale_factor() * node.inverse_scale_factor();
        *drag = Some(cursor);
    }
}

#[cfg(test)]
fn board_fit(viewport: &ComputedNode, center_offset: f32, board: &ComputedNode) -> Option<f32> {
    board_fit_scaled(viewport, center_offset, board, 1.0)
}

fn board_fit_scaled(
    viewport: &ComputedNode,
    center_offset: f32,
    board: &ComputedNode,
    scale: f32,
) -> Option<f32> {
    let inverse_scale = viewport.inverse_scale_factor();
    let available = Vec2::new(
        (viewport.size().x - 2.0 * center_offset / inverse_scale).max(0.0),
        viewport.size().y,
    );
    let size = board.size() / scale;
    if size.x <= 0.0 || size.y <= 0.0 || available.x <= 0.0 || available.y <= 0.0 {
        return None;
    }
    Some((available.x / size.x).min(available.y / size.y).min(1.0))
}

#[derive(Component)]
pub(super) struct ZoomBase {
    node: Node,
    font: Option<FontSize>,
    outline: Option<Outline>,
    pub(super) scale: f32,
}

#[derive(Component)]
pub(super) struct PreviewScale(pub(super) f32);

fn scaled_val(value: Val, scale: f32) -> Val {
    match value {
        Val::Px(value) => px(value * scale),
        value => value,
    }
}

fn scale_rect(rect: &mut UiRect, scale: f32) {
    rect.left = scaled_val(rect.left, scale);
    rect.right = scaled_val(rect.right, scale);
    rect.top = scaled_val(rect.top, scale);
    rect.bottom = scaled_val(rect.bottom, scale);
}

pub(super) fn scaled_node(base: &Node, scale: f32) -> Node {
    let mut node = base.clone();
    for value in [
        &mut node.left,
        &mut node.right,
        &mut node.top,
        &mut node.bottom,
        &mut node.width,
        &mut node.height,
        &mut node.min_width,
        &mut node.min_height,
        &mut node.max_width,
        &mut node.max_height,
        &mut node.flex_basis,
        &mut node.row_gap,
        &mut node.column_gap,
    ] {
        *value = scaled_val(*value, scale);
    }
    for rect in [&mut node.margin, &mut node.padding, &mut node.border] {
        scale_rect(rect, scale);
    }
    for corner in [
        &mut node.border_radius.top_left,
        &mut node.border_radius.top_right,
        &mut node.border_radius.bottom_left,
        &mut node.border_radius.bottom_right,
    ] {
        corner.x = scaled_val(corner.x, scale);
        corner.y = scaled_val(corner.y, scale);
    }
    node
}

#[expect(
    clippy::type_complexity,
    reason = "Both preview and gameplay scale the same node, text, and outline components"
)]
fn scale_descendants(
    commands: &mut Commands,
    root_children: &Children,
    scale: f32,
    children: &Query<&Children, Without<BoardContent>>,
    nodes: &mut Query<
        (
            &mut Node,
            Option<&mut TextFont>,
            Option<&mut Outline>,
            Option<&mut ZoomBase>,
        ),
        Without<BoardContent>,
    >,
) {
    let mut pending: Vec<Entity> = root_children.iter().collect();
    while let Some(entity) = pending.pop() {
        if let Ok(descendants) = children.get(entity) {
            pending.extend(descendants.iter());
        }
        let Ok((mut node, mut font, mut outline, base)) = nodes.get_mut(entity) else {
            continue;
        };
        if let Some(mut base) = base {
            if (base.scale - scale).abs() < 0.0001 {
                continue;
            }
            *node = scaled_node(&base.node, scale);
            if let (Some(font), Some(FontSize::Px(size))) = (&mut font, base.font) {
                font.font_size = FontSize::Px(size * scale);
            }
            if let (Some(outline), Some(original)) = (&mut outline, base.outline) {
                outline.width = scaled_val(original.width, scale);
                outline.offset = scaled_val(original.offset, scale);
            }
            base.scale = scale;
        } else {
            let base = ZoomBase {
                node: node.clone(),
                font: font.as_ref().map(|font| font.font_size),
                outline: outline.as_deref().copied(),
                scale,
            };
            *node = scaled_node(&base.node, scale);
            if let (Some(font), Some(FontSize::Px(size))) = (&mut font, base.font) {
                font.font_size = FontSize::Px(size * scale);
            }
            if let (Some(outline), Some(original)) = (&mut outline, base.outline) {
                outline.width = scaled_val(original.width, scale);
                outline.offset = scaled_val(original.offset, scale);
            }
            commands.entity(entity).insert(base);
        }
    }
}

#[expect(
    clippy::type_complexity,
    reason = "Preview scaling uses the same component query as gameplay"
)]
pub(super) fn apply_preview_scale(
    mut commands: Commands,
    previews: Query<(&Children, &PreviewScale)>,
    children: Query<&Children, Without<BoardContent>>,
    mut nodes: Query<
        (
            &mut Node,
            Option<&mut TextFont>,
            Option<&mut Outline>,
            Option<&mut ZoomBase>,
        ),
        Without<BoardContent>,
    >,
) {
    for (root_children, scale) in &previews {
        scale_descendants(&mut commands, root_children, scale.0, &children, &mut nodes);
    }
}

#[expect(
    clippy::needless_pass_by_value,
    reason = "Bevy passes system parameters by value"
)]
#[expect(
    clippy::type_complexity,
    reason = "The board and its descendants require disjoint mutable queries"
)]
pub(super) fn apply_board_view(
    mut commands: Commands,
    shared: Res<Shared>,
    viewport: Query<(&ComputedNode, &BoardViewport)>,
    mut board: Query<
        (&ComputedNode, &mut UiTransform, &mut BoardScale, &Children),
        With<BoardContent>,
    >,
    children: Query<&Children, Without<BoardContent>>,
    mut nodes: Query<
        (
            &mut Node,
            Option<&mut TextFont>,
            Option<&mut Outline>,
            Option<&mut ZoomBase>,
        ),
        Without<BoardContent>,
    >,
) {
    let (
        Ok((viewport_node, viewport)),
        Ok((board_node, mut transform, mut previous, root_children)),
        Ok(state),
    ) = (viewport.single(), board.single_mut(), shared.0.lock())
    else {
        return;
    };
    let Phase::Playing(playing) = &state.phase else {
        return;
    };
    let Some(fit) = board_fit_scaled(
        viewport_node,
        viewport.center_offset,
        board_node,
        previous.0,
    ) else {
        return;
    };
    let view = playing.board_view;
    let scale = view.zoom * fit;
    let origin = board_node.size() * board_node.inverse_scale_factor() / previous.0 * scale / 2.0;
    transform.translation = Val2::px(
        view.pan.x + viewport.center_offset - origin.x,
        view.pan.y - origin.y,
    );
    transform.scale = Vec2::ONE;
    scale_descendants(&mut commands, root_children, scale, &children, &mut nodes);
    previous.0 = scale;
}

#[cfg(test)]
mod tests {
    use super::super::state::State;
    use super::*;
    use crate::menu::{GameKind, GpMenu};
    use crate::setup;
    use bevy::input::touch::TouchPhase;

    #[test]
    fn fitting_is_independent_of_ui_scale_and_handles_large_boards_and_resizing()
    -> Result<(), &'static str> {
        let node = |size, inverse_scale_factor| ComputedNode {
            size,
            inverse_scale_factor,
            ..default()
        };
        let board = node(Vec2::new(2400.0, 3400.0), 2.0);
        let viewport = node(Vec2::new(900.0, 700.0), 2.0);
        let fit = board_fit(&viewport, 200.0, &board).ok_or("positive sizes")?;
        assert!((fit - 700.0 / 3400.0).abs() < 0.0001);
        assert!(board.size().x * fit <= viewport.size().x - 200.0);
        let resized = node(Vec2::new(600.0, 400.0), 2.0);
        let smaller_fit = board_fit(&resized, 200.0, &board).ok_or("positive sizes")?;
        assert!((smaller_fit - 400.0 / 3400.0).abs() < 0.0001);
        let small_board = node(Vec2::new(100.0, 100.0), 2.0);
        assert_eq!(board_fit(&viewport, 200.0, &small_board), Some(1.0));
        assert_eq!(board_fit(&node(Vec2::ZERO, 1.0), 0.0, &board), None);
        Ok(())
    }

    #[test]
    fn zoom_keeps_the_point_under_the_pointer_and_respects_limits() {
        let mut view = BoardView::default();
        let cursor = Vec2::new(100.0, -50.0);
        let before = (cursor - view.pan) / view.zoom;
        zoom_at(&mut view, cursor, 2.0);
        assert!(((cursor - view.pan) / view.zoom - before).length() < 0.001);
        for _ in 0..100 {
            zoom_at(&mut view, cursor, 10.0);
        }
        assert_eq!(view.zoom, 4.0);
        for _ in 0..100 {
            zoom_at(&mut view, cursor, -10.0);
        }
        assert_eq!(view.zoom, 0.25);
    }

    #[test]
    #[expect(
        clippy::too_many_lines,
        reason = "The test exercises board and nested scroll input in the same running app"
    )]
    fn pointer_navigation_keeps_the_board_and_scroll_areas_independent() -> Result<(), String> {
        let table = setup::tests::two_people(37)?;
        let mut state = State::new(GpMenu::new_menu());
        state.start_playing(table, GameKind::Local);
        let mut app = App::new();
        app.insert_resource(Shared(std::sync::Mutex::new(state)))
            .init_resource::<ButtonInput<MouseButton>>()
            .add_message::<MouseWheel>()
            .add_systems(Update, board_input);
        let window = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        let node = |size, content_size| ComputedNode {
            size,
            content_size,
            inverse_scale_factor: 1.0,
            ..default()
        };
        app.world_mut().spawn((
            BoardViewport {
                center_offset: 80.0,
            },
            node(Vec2::splat(300.0), Vec2::splat(300.0)),
            UiGlobalTransform::from_xy(200.0, 200.0),
        ));
        let board = app
            .world_mut()
            .spawn((
                BoardContent,
                node(Vec2::new(140.0, 300.0), Vec2::new(140.0, 300.0)),
                UiTransform::default(),
            ))
            .id();
        let side = app
            .world_mut()
            .spawn((
                SideScroll,
                node(Vec2::new(200.0, 300.0), Vec2::new(200.0, 600.0)),
                UiGlobalTransform::from_xy(550.0, 200.0),
                ScrollPosition::default(),
            ))
            .id();
        let choices = app
            .world_mut()
            .spawn((
                ChoiceScroll,
                node(Vec2::new(180.0, 100.0), Vec2::new(180.0, 400.0)),
                UiGlobalTransform::from_xy(550.0, 150.0),
                ScrollPosition::default(),
            ))
            .id();
        let abilities = app
            .world_mut()
            .spawn((
                AbilityScroll,
                node(Vec2::new(100.0, 300.0), Vec2::new(100.0, 900.0)),
                UiGlobalTransform::from_xy(120.0, 200.0),
                ScrollPosition::default(),
            ))
            .id();

        app.world_mut()
            .get_mut::<Window>(window)
            .ok_or("window")?
            .set_cursor_position(Some(Vec2::new(120.0, 200.0)));
        app.world_mut().write_message(MouseWheel {
            unit: MouseScrollUnit::Line,
            x: 0.0,
            y: -1.0,
            window,
            phase: TouchPhase::Moved,
        });
        app.update();
        assert_eq!(
            app.world()
                .get::<ScrollPosition>(abilities)
                .ok_or("abilities")?
                .0
                .y,
            36.0
        );
        assert_eq!(
            app.world().get::<UiTransform>(board).ok_or("board")?.scale,
            Vec2::ONE
        );

        app.world_mut()
            .get_mut::<Window>(window)
            .ok_or("window")?
            .set_cursor_position(Some(Vec2::new(250.0, 200.0)));
        app.world_mut().write_message(MouseWheel {
            unit: MouseScrollUnit::Line,
            x: 0.0,
            y: 1.0,
            window,
            phase: TouchPhase::Moved,
        });
        app.update();
        let zoomed = {
            let state = app
                .world()
                .resource::<Shared>()
                .0
                .lock()
                .map_err(|error| error.to_string())?;
            let Phase::Playing(playing) = &state.phase else {
                return Err("game".into());
            };
            playing.board_view
        };
        assert!(zoomed.zoom > 1.0);
        let zoom_pan = zoomed.pan.x;
        assert!(((-30.0 - zoom_pan) / zoomed.zoom + 30.0).abs() < 0.001);

        app.world_mut()
            .get_mut::<Window>(window)
            .ok_or("window")?
            .set_cursor_position(Some(Vec2::new(550.0, 150.0)));
        app.world_mut().write_message(MouseWheel {
            unit: MouseScrollUnit::Line,
            x: 0.0,
            y: -1.0,
            window,
            phase: TouchPhase::Moved,
        });
        app.update();
        assert_eq!(
            app.world()
                .get::<ScrollPosition>(choices)
                .ok_or("choices")?
                .0
                .y,
            36.0
        );
        assert_eq!(
            app.world().get::<ScrollPosition>(side).ok_or("side")?.0.y,
            0.0
        );
        {
            let state = app
                .world()
                .resource::<Shared>()
                .0
                .lock()
                .map_err(|error| error.to_string())?;
            let Phase::Playing(playing) = &state.phase else {
                return Err("game".into());
            };
            assert_eq!(playing.board_view.zoom, zoomed.zoom);
            assert_eq!(playing.board_view.pan, zoomed.pan);
        }
        app.world_mut()
            .get_mut::<ScrollPosition>(choices)
            .ok_or("choices")?
            .0
            .y = 300.0;
        app.world_mut().write_message(MouseWheel {
            unit: MouseScrollUnit::Line,
            x: 0.0,
            y: -1.0,
            window,
            phase: TouchPhase::Moved,
        });
        app.update();
        assert_eq!(
            app.world().get::<ScrollPosition>(side).ok_or("side")?.0.y,
            36.0
        );

        app.world_mut()
            .get_mut::<Window>(window)
            .ok_or("window")?
            .set_cursor_position(Some(Vec2::new(200.0, 200.0)));
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Middle);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .clear();
        app.world_mut()
            .get_mut::<Window>(window)
            .ok_or("window")?
            .set_cursor_position(Some(Vec2::new(230.0, 220.0)));
        app.update();
        let state = app
            .world()
            .resource::<Shared>()
            .0
            .lock()
            .map_err(|error| error.to_string())?;
        let Phase::Playing(playing) = &state.phase else {
            return Err("game".into());
        };
        assert!((playing.board_view.pan - Vec2::new(zoom_pan + 30.0, 20.0)).length() < 0.001);
        drop(state);

        app.world()
            .resource::<Shared>()
            .0
            .lock()
            .map_err(|error| error.to_string())?
            .leave_game();
        Ok(())
    }
}
