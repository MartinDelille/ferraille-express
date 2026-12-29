//! Orthographic camera: top view, or tilted view with the C key.

use std::f32::consts::FRAC_PI_2;

use bevy::camera::ScalingMode;
use bevy::prelude::*;

use crate::interface::{BOTTOM_HEIGHT, RIGHT_WIDTH};
use crate::session::Session;

const TILTED_ANGLE: f32 = 0.85;
const DISTANCE: f32 = 40.0;

#[derive(Component)]
pub struct MainCamera;

#[derive(Resource)]
struct ViewState {
    tilted: bool,
    angle: f32,
}

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ViewState {
            tilted: false,
            angle: FRAC_PI_2,
        })
        .add_systems(Startup, spawn_camera)
        .add_systems(Update, (toggle_view, frame_board).chain());
    }
}

fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        MainCamera,
        Camera3d::default(),
        Projection::Orthographic(OrthographicProjection::default_3d()),
    ));
}

fn toggle_view(keys: Res<ButtonInput<KeyCode>>, time: Res<Time>, mut view: ResMut<ViewState>) {
    if keys.just_pressed(KeyCode::KeyC) {
        view.tilted = !view.tilted;
    }
    let target = if view.tilted { TILTED_ANGLE } else { FRAC_PI_2 };
    if view.angle != target {
        view.angle = view
            .angle
            .lerp(target, 1.0 - (-8.0 * time.delta_secs()).exp());
        if (view.angle - target).abs() < 0.001 {
            view.angle = target;
        }
    }
}

/// Centers the board in the area that the interface leaves free.
fn frame_board(
    view: Res<ViewState>,
    session: Res<Session>,
    window: Single<&Window>,
    camera: Single<(&mut Transform, &mut Projection), With<MainCamera>>,
) {
    let board = session.game.board();
    let size = Vec2::new(board.width() as f32, board.height() as f32);
    let available = Vec2::new(
        (window.width() - RIGHT_WIDTH).max(100.0),
        (window.height() - BOTTOM_HEIGHT).max(100.0),
    );
    // Scene units per pixel, with a margin of half a cell.
    let scale = ((size + 1.0) / available).max_element();

    let (mut pose, mut projection) = camera.into_inner();
    let rotation = Quat::from_rotation_x(-view.angle);
    let center = Vec3::new((size.x - 1.0) / 2.0, 0.0, (size.y - 1.0) / 2.0);
    let shift = Vec3::new(RIGHT_WIDTH, -BOTTOM_HEIGHT, 0.0) / 2.0 * scale;
    pose.rotation = rotation;
    pose.translation = center + rotation * (shift + Vec3::Z * DISTANCE);
    if let Projection::Orthographic(ortho) = &mut *projection {
        ortho.scaling_mode = ScalingMode::FixedVertical {
            viewport_height: window.height() * scale,
        };
    }
}
