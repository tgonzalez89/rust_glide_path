//! Playing the scene's motions (`ui/motion.rs`) with `UiTransform`, and scaling the UI with
//! the window.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::ui::motion::Motion;

/// The size the screens are laid out for; the UI scales to fit the window.
pub(super) const DESIGN_SIZE: Vec2 = Vec2::new(1840.0, 1200.0);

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
    match motion {
        Motion::Move { dx, dy } => pose.translation = Val2::px(dx * (1.0 - e), dy * (1.0 - e)),
        Motion::Turn { from } => pose.rotation = Rot2::degrees((turn - from).mul_add(e, from)),
        Motion::Appear => pose.scale = Vec2::splat(0.6f32.mul_add(ease_out_back(p), 0.4)),
        Motion::Roll => {
            pose.rotation = Rot2::degrees(360.0f32.mul_add(1.0 - e, turn));
            pose.scale = Vec2::splat(0.4f32.mul_add(e, 0.6));
        }
        Motion::Vanish => pose.scale = Vec2::splat(1.0 - e),
    }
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
    mut moving: Query<(Entity, &mut Animate, &mut UiTransform)>,
) {
    for (entity, mut animate, mut transform) in &mut moving {
        animate.elapsed += time.delta_secs();
        let p = (animate.elapsed / duration(animate.motion)).min(1.0);
        *transform = pose(animate.motion, animate.turn, p);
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
pub(super) fn scale_ui(windows: Query<&Window, With<PrimaryWindow>>, mut scale: ResMut<UiScale>) {
    if let Ok(window) = windows.single() {
        let fit = (window.width() / DESIGN_SIZE.x).min(window.height() / DESIGN_SIZE.y);
        let fit = fit.clamp(0.3, 3.0);
        if (scale.0 - fit).abs() > f32::EPSILON {
            scale.0 = fit;
        }
    }
}
