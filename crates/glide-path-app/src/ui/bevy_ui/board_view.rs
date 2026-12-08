//! Mouse navigation for the gameplay board and the choices panel.

use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use super::play::{BoardContent, BoardView, BoardViewport, ChoiceScroll, SideScroll};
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
    viewport: Query<(&ComputedNode, &UiGlobalTransform), With<BoardViewport>>,
    mut choices: Query<
        (&ComputedNode, &UiGlobalTransform, &mut ScrollPosition),
        (With<ChoiceScroll>, Without<SideScroll>),
    >,
    mut side: Query<
        (&ComputedNode, &UiGlobalTransform, &mut ScrollPosition),
        (With<SideScroll>, Without<ChoiceScroll>),
    >,
    mut board: Query<&mut UiTransform, With<BoardContent>>,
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
    let Ok((node, transform)) = viewport.single() else {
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
        let local = (physical - centre) * node.inverse_scale_factor();
        zoom_at(view, local, scroll);
    }
    if let Some(last) = *drag {
        view.pan += (cursor - last) * window.scale_factor() * node.inverse_scale_factor();
        *drag = Some(cursor);
    }
    if let Ok(mut transform) = board.single_mut() {
        transform.translation = Val2::px(view.pan.x, view.pan.y);
        transform.scale = Vec2::splat(view.zoom);
    }
}

#[cfg(test)]
mod tests {
    use super::super::state::State;
    use super::*;
    use crate::menu::{GameKind, GpMenu};
    use crate::setup;
    use bevy::input::touch::TouchPhase;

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
            BoardViewport,
            node(Vec2::splat(300.0), Vec2::splat(300.0)),
            UiGlobalTransform::from_xy(200.0, 200.0),
        ));
        let board = app
            .world_mut()
            .spawn((BoardContent, UiTransform::default()))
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
        let transform = app.world().get::<UiTransform>(board).ok_or("board")?;
        assert!(transform.scale.x > 1.0);
        let zoomed = *transform;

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
        assert_eq!(
            *app.world().get::<UiTransform>(board).ok_or("board")?,
            zoomed
        );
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
        assert!((playing.board_view.pan - Vec2::new(24.0, 20.0)).length() < 0.001);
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
