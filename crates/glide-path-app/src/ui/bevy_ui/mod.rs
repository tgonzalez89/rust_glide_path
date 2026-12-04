//! Graphical front end built with Bevy UI. For now it only opens a window; the menus and the
//! cockpit come next.

use bevy::prelude::*;

const BACKGROUND: Color = Color::srgb(0.12, 0.13, 0.16);
const TEXT_COLOR: Color = Color::srgb(0.92, 0.92, 0.92);

/// Open a window and run until it is closed.
pub(super) fn run() -> Result<(), Box<dyn std::error::Error>> {
    let exit = App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Glide Path".to_owned(),
                resolution: (960, 720).into(),
                ..default()
            }),
            ..default()
        }))
        .insert_resource(ClearColor(BACKGROUND))
        .add_systems(Startup, setup)
        .run();
    if exit.is_error() {
        Err(format!("Bevy exited with an error: {exit:?}").into())
    } else {
        Ok(())
    }
}

/// Spawn the camera and a placeholder title.
fn setup(mut commands: Commands) {
    commands.spawn(Camera2d);
    commands
        .spawn(Node {
            width: percent(100),
            height: percent(100),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        })
        .with_child((
            Text::new("Glide Path - the graphical front end is coming."),
            TextColor(TEXT_COLOR),
        ));
}
