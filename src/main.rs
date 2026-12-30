//! Ferraille Express: a race of programmed robots in a factory.

mod animation;
mod camera;
mod interface;
mod layout;
mod scene;
mod session;

use bevy::prelude::*;

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Ferraille Express".into(),
                resolution: (1280, 860).into(),
                // On the web, fill the page. Other platforms ignore this.
                fit_canvas_to_parent: true,
                ..default()
            }),
            ..default()
        }))
        .add_plugins((
            session::SessionPlugin,
            layout::LayoutPlugin,
            scene::ScenePlugin,
            camera::CameraPlugin,
            animation::AnimationPlugin,
            interface::InterfacePlugin,
        ))
        .run();
}
