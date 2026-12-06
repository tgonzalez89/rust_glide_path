//! Playing the scene's motions (`ui/motion.rs`) with `UiTransform`, and scaling the UI with
//! the window.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::ui::motion::Motion;

/// The size the screens are laid out for; the UI scales to fit the window.
pub(super) const DESIGN_SIZE: Vec2 = Vec2::new(1840.0, 1200.0);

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
    pivot: Vec2,
    elapsed: f32,
}

impl Animate {
    pub(super) const fn new(motion: Motion, turn: f32) -> Self {
        Self {
            motion,
            turn,
            pivot: Vec2::ZERO,
            elapsed: 0.0,
        }
    }

    pub(super) const fn with_pivot(mut self, pivot: Vec2) -> Self {
        self.pivot = pivot;
        self
    }

    /// Where it is at the start, so the first frame is already in motion.
    pub(super) fn start(&self) -> UiTransform {
        pose(self.motion, self.turn, self.pivot, 0.0)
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
fn pose(motion: Motion, turn: f32, pivot: Vec2, p: f32) -> UiTransform {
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
    let offset = movement + pivot - pose.rotation * (pivot * pose.scale);
    pose.translation = Val2::px(offset.x, offset.y);
    pose
}

pub(super) fn resting(turn: f32, pivot: Vec2) -> UiTransform {
    let rotation = Rot2::degrees(turn);
    let offset = pivot - rotation * pivot;
    UiTransform {
        rotation,
        translation: Val2::px(offset.x, offset.y),
        ..default()
    }
}

/// Move every animating element on; a finished one rests (or, vanishing, goes).
#[expect(
    clippy::needless_pass_by_value,
    reason = "Bevy passes system parameters by value"
)]
pub(super) fn animate(
    time: Res<Time>,
    mut commands: Commands,
    mut moving: Query<(Entity, &mut Animate, &mut UiTransform)>,
) {
    for (entity, mut animate, mut transform) in &mut moving {
        animate.elapsed += time.delta_secs();
        let p = (animate.elapsed / duration(animate.motion)).min(1.0);
        *transform = pose(animate.motion, animate.turn, animate.pivot, p);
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
    fn rotations_and_animations_keep_the_configured_pivot_fixed() -> Result<(), &'static str> {
        let pivot = Vec2::new(-20.0, 10.0);
        for transform in [
            resting(90.0, pivot),
            pose(Motion::Turn { from: 0.0 }, 90.0, pivot, 0.5),
            pose(Motion::Appear, 90.0, pivot, 0.5),
        ] {
            let Val2 {
                x: Val::Px(x),
                y: Val::Px(y),
            } = transform.translation
            else {
                return Err("expected pixel translation");
            };
            let transformed = Vec2::new(x, y) + transform.rotation * (pivot * transform.scale);
            assert!((transformed - pivot).length() < 0.001);
        }
        Ok(())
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
