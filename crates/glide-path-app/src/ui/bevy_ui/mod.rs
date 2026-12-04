//! Graphical front end built with Bevy UI.
//!
//! The window shows one of three phases: the menus, a waiting screen while a game is set up,
//! or the game. The whole screen is rebuilt when the phase or the menu changes; the status
//! line (with the clock) is refreshed every frame.

mod animate;
mod draw;
mod play;
mod screens;
mod state;
mod systems;
mod widgets;

use std::sync::Mutex;

use bevy::asset::AssetId;
use bevy::prelude::*;
use bevy::window::WindowResizeConstraints;

use self::animate::{animate, scale_ui};
use self::draw::SkinArt;
use self::screens::rebuild_screen;
use self::state::{Shared, State};
use self::systems::{
    advance, game_keys, on_activate, on_escape, refresh_message, refresh_status, show_hint,
    show_hover, sync_text_inputs, toggle_drawn,
};
use crate::menu::GpMenu;
use crate::ui::skin::{Skin, assets_root};

pub(super) const BACKGROUND: Color = Color::srgb(0.10, 0.12, 0.16);
pub(super) const PANEL: Color = Color::srgb(0.14, 0.17, 0.22);
pub(super) const BUTTON: Color = Color::srgb(0.22, 0.26, 0.33);
pub(super) const BUTTON_HOVER: Color = Color::srgb(0.29, 0.35, 0.45);
pub(super) const FIELD: Color = Color::srgb(0.07, 0.08, 0.11);
pub(super) const TEXT_COLOR: Color = Color::srgb(0.92, 0.93, 0.95);
pub(super) const DIM_TEXT: Color = Color::srgb(0.60, 0.64, 0.70);
pub(super) const ACCENT: Color = Color::srgb(0.55, 0.75, 1.0);
pub(super) const ERROR_COLOR: Color = Color::srgb(1.0, 0.48, 0.45);
pub(super) const SELECTION: Color = Color::srgb(0.25, 0.45, 0.80);

/// The bundled font (SIL Open Font License, see `assets/fonts/OFL.txt`).
const FONT: &[u8] = include_bytes!("../../../assets/fonts/AtkinsonHyperlegibleNext.ttf");

/// Open a window and run until it is closed or the user quits.
pub(super) fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = App::new();
    let assets = assets_root();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Glide Path".to_owned(),
                    resolution: (1280, 800).into(),
                    resize_constraints: WindowResizeConstraints {
                        min_width: 640.0,
                        min_height: 400.0,
                        ..default()
                    },
                    ..default()
                }),
                ..default()
            })
            .set(AssetPlugin {
                file_path: assets.to_string_lossy().into_owned(),
                ..default()
            }),
    );
    use_bundled_font(&mut app)?;
    let art = skin_art(&mut app, &assets);
    app.insert_resource(art);
    let exit = app
        .insert_resource(ClearColor(BACKGROUND))
        .insert_resource(Shared(Mutex::new(State::new(GpMenu::new_menu()))))
        .add_systems(Startup, |mut commands: Commands| {
            commands.spawn(Camera2d);
        })
        .add_systems(
            Update,
            (
                advance,
                on_escape,
                toggle_drawn,
                game_keys,
                sync_text_inputs,
                rebuild_screen,
                refresh_message,
                refresh_status,
                show_hover,
                show_hint,
                animate,
                scale_ui,
            )
                .chain(),
        )
        .add_observer(on_activate)
        .run();
    if exit.is_error() {
        Err(format!("Bevy exited with an error: {exit:?}").into())
    } else {
        Ok(())
    }
}

/// The skin built into the binary.
#[cfg(feature = "embed-assets")]
const SKIN_FILES: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/embedded_skin.rs"));

/// The skin: built into the binary (unless `GLIDE_PATH_ASSETS` names a folder to use instead),
/// else from the assets folder. A broken skin is logged and not used.
fn skin_art(app: &mut App, assets: &std::path::Path) -> SkinArt {
    #[cfg(feature = "embed-assets")]
    if std::env::var_os("GLIDE_PATH_ASSETS").is_none() {
        let skin = Skin::from_files(SKIN_FILES).unwrap_or_else(|error| {
            warn!("the skin is not used: {error}");
            Skin::default()
        });
        let mut images = app.world_mut().resource_mut::<Assets<Image>>();
        return SkinArt::embedded(skin, SKIN_FILES, &mut images);
    }
    let skin = Skin::load(assets).unwrap_or_else(|error| {
        warn!("the skin is not used: {error}");
        Skin::default()
    });
    SkinArt::new(skin, app.world().resource::<AssetServer>())
}

/// Make the bundled font the default one, so every text uses it without naming it.
fn use_bundled_font(app: &mut App) -> Result<(), Box<dyn std::error::Error>> {
    app.world_mut()
        .resource_mut::<Assets<Font>>()
        .insert(AssetId::default(), Font::from_bytes(FONT.to_vec()))
        .map_err(|error| format!("could not install the font: {error:?}"))?;
    Ok(())
}
