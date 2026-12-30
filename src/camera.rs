//! Camera: whole board seen from above or tilted, and a 3D view that follows a
//! robot while the turn runs.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::camera::Viewport;
use bevy::prelude::*;

use crate::animation::{AnimateTurn, Dashboard};
use crate::layout::Layout;
use crate::scene::RobotModel;
use crate::session::{PLAYER, Phase, Session};

/// Speed factor of the fast turns.
const FAST_FORWARD: f32 = 4.0;
const TILTED_ANGLE: f32 = 0.85;
/// Seconds to fly between the board view and the chase view.
const FLIGHT: f32 = 0.9;
/// Field of view of the board view: so narrow that the board looks flat. A real
/// orthographic projection needs other shaders, and the scene disappears while
/// they compile.
const BOARD_FOV: f32 = 0.12;

/// Seconds to glide from one robot to the next.
const GLIDE: f32 = 1.1;

/// A wide angle close to the ground gives a strong perspective.
const CHASE_FOV: f32 = 1.15;
const CHASE_PITCH: f32 = 0.33;
/// Height of the visible area at the distance of the robot.
const CHASE_HEIGHT: f32 = 4.3;
/// The camera looks at a point in front of the robot.
const CHASE_LEAD: f32 = 0.7;
const CHASE_AIM_HEIGHT: f32 = 0.35;
/// Higher values make the camera catch up faster.
const CHASE_MOVE_RATE: f32 = 7.0;
const CHASE_TURN_RATE: f32 = 4.5;

#[derive(Component)]
pub struct MainCamera;

/// What the camera does while the turn runs.
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Follow {
    /// The robot that moves.
    #[default]
    Active,
    Player,
    /// The camera stays on the whole board.
    Nobody,
}

impl Follow {
    pub fn name(self) -> &'static str {
        match self {
            Self::Player => "votre robot",
            Self::Active => "robot actif",
            Self::Nobody => "plateau",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Active => Self::Player,
            Self::Player => Self::Nobody,
            Self::Nobody => Self::Active,
        }
    }
}

/// What the player chooses with the C and V keys or with the buttons.
#[derive(Resource, Default)]
pub struct ViewSettings {
    pub tilted: bool,
    pub follow: Follow,
    /// Fast turns. The space bar does the same while it is held.
    pub fast: bool,
}

impl ViewSettings {
    /// Speed factor of the turn and of the camera.
    pub fn speed(&self, keys: &ButtonInput<KeyCode>) -> f32 {
        if self.fast || keys.pressed(KeyCode::Space) {
            FAST_FORWARD
        } else {
            1.0
        }
    }
}

/// Current angle of the board view.
#[derive(Resource)]
struct BoardAngle(f32);

/// Position of the camera behind the robot that it follows.
#[derive(Resource, Default)]
pub struct Chase {
    /// 0 in the board view, 1 behind the robot.
    progress: f32,
    focus: Vec3,
    yaw: f32,
    flying_in: bool,
    /// The robot that the camera follows.
    robot: usize,
    glide: Option<Glide>,
}

/// Move of the camera from one robot to the next.
struct Glide {
    progress: f32,
    focus: Vec3,
    yaw: f32,
}

impl Chase {
    /// The turn waits until the camera is behind the robot.
    pub fn is_on_the_way(&self) -> bool {
        self.flying_in || self.glide.is_some()
    }

    pub fn is_close(&self) -> bool {
        self.progress > 0.0
    }
}

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(BoardAngle(FRAC_PI_2))
            .init_resource::<ViewSettings>()
            .init_resource::<Chase>()
            .add_systems(Startup, spawn_cameras)
            .add_systems(
                Update,
                (handle_keys, tilt_board_view, chase_robot, place_camera)
                    .chain()
                    .after(AnimateTurn),
            );
    }
}

fn spawn_cameras(mut commands: Commands) {
    commands.spawn((
        MainCamera,
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection::default()),
    ));
    // The scene only fills the area that the panels leave free, so the
    // interface needs its own camera on the whole window.
    commands.spawn((
        Camera2d,
        Camera {
            order: 1,
            clear_color: ClearColorConfig::None,
            ..default()
        },
        IsDefaultUiCamera,
    ));
}

fn handle_keys(keys: Res<ButtonInput<KeyCode>>, mut view: ResMut<ViewSettings>) {
    if keys.just_pressed(KeyCode::KeyC) {
        view.tilted = !view.tilted;
    }
    if keys.just_pressed(KeyCode::KeyV) {
        view.follow = view.follow.next();
    }
}

fn tilt_board_view(time: Res<Time>, view: Res<ViewSettings>, mut angle: ResMut<BoardAngle>) {
    let target = if view.tilted { TILTED_ANGLE } else { FRAC_PI_2 };
    if angle.0 != target {
        angle.0 = angle.0.lerp(target, catch_up(8.0, time.delta_secs()));
        if (angle.0 - target).abs() < 0.001 {
            angle.0 = target;
        }
    }
}

/// Part of the remaining distance to cover, whatever the frame rate.
fn catch_up(rate: f32, seconds: f32) -> f32 {
    1.0 - (-rate * seconds).exp()
}

/// Slow start and slow end, for a progress between 0 and 1.
fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// Shortest equivalent of an angle, between -PI and PI.
fn wrap(angle: f32) -> f32 {
    (angle + PI).rem_euclid(TAU) - PI
}

fn chase_robot(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    phase: Res<State<Phase>>,
    view: Res<ViewSettings>,
    dashboard: Res<Dashboard>,
    models: Query<(&RobotModel, &Transform), Without<MainCamera>>,
    mut chase: ResMut<Chase>,
) {
    let seconds = time.delta_secs() * view.speed(&keys);
    let close = *phase.get() == Phase::Running && view.follow != Follow::Nobody;
    let robot = match view.follow {
        Follow::Active => dashboard.active_robot.unwrap_or(PLAYER),
        _ => PLAYER,
    };
    if close && let Some((_, model)) = models.iter().find(|(model, _)| model.0 == robot) {
        let forward = model.rotation * Vec3::NEG_Z;
        let yaw = (-forward.x).atan2(-forward.z);
        // A robot that falls goes down, but the camera stays above the board.
        let place = model.translation.with_y(0.0);
        if chase.progress == 0.0 {
            chase.focus = place;
            chase.yaw = yaw;
            chase.robot = robot;
        }
        if chase.robot != robot {
            chase.robot = robot;
            chase.glide = Some(Glide {
                progress: 0.0,
                focus: chase.focus,
                yaw: chase.yaw,
            });
        }
        if let Some(mut glide) = chase.glide.take() {
            glide.progress = (glide.progress + seconds / GLIDE).min(1.0);
            let blend = smooth(glide.progress);
            chase.focus = glide.focus.lerp(place, blend);
            chase.yaw = wrap(glide.yaw + wrap(yaw - glide.yaw) * blend);
            if glide.progress < 1.0 {
                chase.glide = Some(glide);
            }
        } else {
            let focus = chase.focus.lerp(place, catch_up(CHASE_MOVE_RATE, seconds));
            chase.focus = focus;
            let turn = wrap(yaw - chase.yaw) * catch_up(CHASE_TURN_RATE, seconds);
            chase.yaw = wrap(chase.yaw + turn);
        }
    } else {
        chase.glide = None;
    }
    let step = seconds / FLIGHT;
    chase.progress = (chase.progress + if close { step } else { -step }).clamp(0.0, 1.0);
    chase.flying_in = close && chase.progress < 1.0;
}

/// Blends the board view and the chase view.
fn place_camera(
    angle: Res<BoardAngle>,
    chase: Res<Chase>,
    layout: Res<Layout>,
    session: Res<Session>,
    window: Single<&Window>,
    camera: Single<(&mut Camera, &mut Transform, &mut Projection), With<MainCamera>>,
) {
    let (mut camera, mut pose, mut projection) = camera.into_inner();
    let window_size = window.physical_size();
    if window_size.min_element() == 0 {
        return;
    }
    let corner = |point: Vec2| (point * window.scale_factor()).round().as_uvec2();
    // The viewport must stay in the window, even while the window shrinks.
    let start = corner(layout.board.min).min(window_size - 1);
    let end = corner(layout.board.max).clamp(start + 1, window_size);
    let area = (start, end - start);
    if camera
        .viewport
        .as_ref()
        .map(|v| (v.physical_position, v.physical_size))
        != Some(area)
    {
        camera.viewport = Some(Viewport {
            physical_position: area.0,
            physical_size: area.1,
            ..default()
        });
    }

    let board = session.game.board();
    let size = Vec2::new(board.width() as f32, board.height() as f32);
    let board_height = layout.board.height() / layout.cell;
    let board_center = Vec3::new(size.x - 1.0, 0.0, size.y - 1.0) / 2.0;

    let blend = smooth(chase.progress);
    let yaw = Quat::from_rotation_y(chase.yaw);
    let chase_focus = chase.focus + yaw * Vec3::NEG_Z * CHASE_LEAD + Vec3::Y * CHASE_AIM_HEIGHT;
    let focus = board_center.lerp(chase_focus, blend);
    let pitch = angle.0.lerp(CHASE_PITCH, blend);
    let fov = BOARD_FOV.lerp(CHASE_FOV, blend);
    // A constant zoom speed needs a geometric blend.
    let height = board_height * (CHASE_HEIGHT / board_height).powf(blend);
    let distance = height / (2.0 * (fov / 2.0).tan());
    pose.rotation = Quat::from_rotation_y(chase.yaw * blend) * Quat::from_rotation_x(-pitch);
    pose.translation = focus + pose.rotation * Vec3::Z * distance;
    if let Projection::Perspective(perspective) = &mut *projection {
        perspective.fov = fov;
    }
}
