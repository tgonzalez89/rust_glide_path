//! Playing the scene's motions (`ui/motion.rs`) with `UiTransform`, and scaling the UI with
//! the window.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::ui::motion::Motion;

/// The size the screens are laid out for; the UI scales to fit the window.
pub(super) const DESIGN_SIZE: Vec2 = Vec2::new(1800.0, 1140.0);

#[derive(Resource)]
pub(super) struct DesignSize(pub(super) Vec2);

impl Default for DesignSize {
    fn default() -> Self {
        Self(DESIGN_SIZE)
    }
}

/// An element still moving into place (or, for [`Motion::Vanish`], away).
#[derive(Component, Debug, Clone, Copy)]
pub(super) struct Animate {
    motion: Motion,
    /// The element's resting angle.
    turn: f32,
    elapsed: f32,
}

impl Animate {
    pub(super) const fn new(motion: Motion, turn: f32) -> Self {
        Self {
            motion,
            turn,
            elapsed: 0.0,
        }
    }

    /// Where it is at the start, so the first frame is already in motion.
    pub(super) fn start(&self) -> UiTransform {
        pose(self.motion, self.turn, 0.0)
    }
}

/// How long a motion takes, in seconds.
const fn duration(motion: Motion) -> f32 {
    match motion {
        Motion::Move { .. } => 0.5,
        Motion::Turn { .. } | Motion::Roll => 0.45,
        Motion::Appear => 0.3,
        Motion::Vanish => 0.35,
    }
}

/// Fast at first, gently into place.
fn ease_out(p: f32) -> f32 {
    1.0 - (1.0 - p).powi(3)
}

/// Overshoots a little before settling (for things popping in).
fn ease_out_back(p: f32) -> f32 {
    let c: f32 = 1.7;
    let q = p - 1.0;
    (c + 1.0).mul_add(q.powi(3), c * q.powi(2)) + 1.0
}

/// The transform of `motion` at progress `p` (0 to 1) for an element resting at `turn`.
fn pose(motion: Motion, turn: f32, p: f32) -> UiTransform {
    let e = ease_out(p);
    let mut pose = UiTransform::from_rotation(Rot2::degrees(turn));
    let mut movement = Vec2::ZERO;
    match motion {
        Motion::Move { dx, dy } => movement = Vec2::new(dx, dy) * (1.0 - e),
        Motion::Turn { from } => pose.rotation = Rot2::degrees((turn - from).mul_add(e, from)),
        Motion::Appear => pose.scale = Vec2::splat(0.6f32.mul_add(ease_out_back(p), 0.4)),
        Motion::Roll => {
            pose.rotation = Rot2::degrees(360.0f32.mul_add(1.0 - e, turn));
            pose.scale = Vec2::splat(0.4f32.mul_add(e, 0.6));
        }
        Motion::Vanish => pose.scale = Vec2::splat(1.0 - e),
    }
    pose.translation = Val2::px(movement.x, movement.y);
    pose
}

/// Move every animating element on; a finished one rests (or, vanishing, goes).
#[expect(
    clippy::needless_pass_by_value,
    reason = "Bevy passes system parameters by value"
)]
pub(super) fn animate(
    time: Res<Time>,
    mut commands: Commands,
    mut moving: Query<(
        Entity,
        &mut Animate,
        &mut UiTransform,
        Option<&super::board_view::ZoomBase>,
    )>,
) {
    for (entity, mut animate, mut transform, zoom) in &mut moving {
        animate.elapsed += time.delta_secs();
        let p = (animate.elapsed / duration(animate.motion)).min(1.0);
        *transform = pose(animate.motion, animate.turn, p);
        if let Some(zoom) = zoom {
            if let Val::Px(x) = &mut transform.translation.x {
                *x *= zoom.scale;
            }
            if let Val::Px(y) = &mut transform.translation.y {
                *y *= zoom.scale;
            }
        }
        if p >= 1.0 {
            if animate.motion == Motion::Vanish {
                commands.entity(entity).despawn();
            } else {
                commands.entity(entity).remove::<Animate>();
            }
        }
    }
}

/// Scale the whole UI so the screens fit the window.
#[expect(
    clippy::needless_pass_by_value,
    reason = "Bevy passes system parameters by value"
)]
pub(super) fn scale_ui(
    windows: Query<&Window, With<PrimaryWindow>>,
    design: Res<DesignSize>,
    mut scale: ResMut<UiScale>,
) {
    if let Ok(window) = windows.single() {
        let fit = fit_scale(Vec2::new(window.width(), window.height()), design.0);
        if (scale.0 - fit).abs() > f32::EPSILON {
            scale.0 = fit;
        }
    }
}

fn fit_scale(window: Vec2, design: Vec2) -> f32 {
    (window.x / design.x).min(window.y / design.y).min(3.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotations_and_scale_animations_keep_the_piece_centre_fixed() {
        for motion in [
            Motion::Turn { from: 0.0 },
            Motion::Appear,
            Motion::Roll,
            Motion::Vanish,
        ] {
            for progress in [0.0, 0.25, 0.5, 1.0] {
                let transform = pose(motion, 90.0, progress);
                assert_eq!(transform.translation, Val2::px(0.0, 0.0));
            }
        }
        let transform = pose(
            Motion::Move {
                dx: 20.0,
                dy: -40.0,
            },
            90.0,
            0.5,
        );
        assert_eq!(transform.translation, Val2::px(2.5, -5.0));
    }

    #[test]
    fn large_designs_fit_even_when_scale_is_below_the_old_minimum() {
        let window = Vec2::new(640.0, 400.0);
        let design = Vec2::new(6000.0, 4000.0);
        let scale = fit_scale(window, design);
        assert!(scale < 0.3);
        assert!(design.x * scale <= window.x);
        assert!(design.y * scale <= window.y);
    }

    #[test]
    fn ui_scale_tracks_the_actual_design_and_window_size() -> Result<(), &'static str> {
        let mut app = App::new();
        app.init_resource::<UiScale>()
            .insert_resource(DesignSize(Vec2::new(6000.0, 4000.0)))
            .add_systems(Update, scale_ui);
        let window = app
            .world_mut()
            .spawn((
                Window {
                    resolution: (640, 400).into(),
                    ..default()
                },
                PrimaryWindow,
            ))
            .id();
        app.update();
        assert!((app.world().resource::<UiScale>().0 - 0.1).abs() < 0.0001);
        {
            let mut entity = app.world_mut().entity_mut(window);
            let mut window = entity.get_mut::<Window>().ok_or("window")?;
            window.resolution.set(1200.0, 800.0);
        }
        app.update();
        assert!((app.world().resource::<UiScale>().0 - 0.2).abs() < 0.0001);
        Ok(())
    }
}
