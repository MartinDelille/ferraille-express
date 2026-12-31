//! The board and the robots, as simple shapes created in code.

use bevy::prelude::*;
use rules::{Board, Cell, Direction, Robot, Terrain};

use crate::animation::BEAM_HEIGHT;
use crate::camera::MainCamera;
use crate::layout::Layout;
use crate::session::{PLAYER, Session, color};

/// Index of the robot in the game.
#[derive(Component, Clone, Copy)]
pub struct RobotModel(pub usize);

/// Interface text attached to a point of the scene.
#[derive(Component)]
struct SceneLabel(Vec3);

pub struct ScenePlugin;

impl Plugin for ScenePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(Color::srgb(0.07, 0.08, 0.10)))
            .add_systems(Startup, (spawn_lights, spawn_board, spawn_robots))
            .add_systems(Update, resize_labels.run_if(resource_changed::<Layout>))
            .add_systems(PostUpdate, place_labels.after(TransformSystems::Propagate));
    }
}

/// Center of a cell. The north of the board is towards -Z.
pub fn position(cell: Cell) -> Vec3 {
    Vec3::new(cell.x as f32, 0.0, cell.y as f32)
}

pub fn orientation(direction: Direction) -> Quat {
    Quat::from_rotation_y(-(direction as usize as f32) * std::f32::consts::FRAC_PI_2)
}

pub fn pose(robot: &Robot) -> Transform {
    Transform::from_translation(position(robot.cell)).with_rotation(orientation(robot.direction))
}

fn spawn_lights(mut commands: Commands) {
    commands.insert_resource(GlobalAmbientLight {
        brightness: 450.0,
        ..default()
    });
    commands.spawn((
        DirectionalLight {
            illuminance: 7000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-5.0, 12.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

/// Creates colored objects without repeating the resource calls.
struct Builder<'a, 'w, 's> {
    commands: Commands<'w, 's>,
    meshes: &'a mut Assets<Mesh>,
    materials: &'a mut Assets<StandardMaterial>,
}

impl Builder<'_, '_, '_> {
    fn part(
        &mut self,
        shape: impl Into<Mesh>,
        color: Color,
        pose: Transform,
    ) -> (Mesh3d, MeshMaterial3d<StandardMaterial>, Transform) {
        (
            Mesh3d(self.meshes.add(shape)),
            MeshMaterial3d(self.materials.add(StandardMaterial {
                base_color: color,
                perceptual_roughness: 0.8,
                ..default()
            })),
            pose,
        )
    }

    fn place(&mut self, shape: impl Into<Mesh>, color: Color, pose: Transform) {
        let part = self.part(shape, color, pose);
        self.commands.spawn(part);
    }
}

fn spawn_board(
    commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    session: Res<Session>,
) {
    let mut builder = Builder {
        commands,
        meshes: &mut meshes,
        materials: &mut materials,
    };
    let board = session.game.board();
    for cell in board.cells() {
        spawn_cell(&mut builder, board, cell);
    }
    for &start in board.starts() {
        builder.place(
            Torus::new(0.30, 0.36),
            Color::srgb(0.75, 0.75, 0.78),
            Transform::from_translation(position(start)).with_scale(Vec3::new(1.0, 0.3, 1.0)),
        );
    }
    spawn_walls(&mut builder, board);
    spawn_lasers(&mut builder, board);
}

fn spawn_cell(builder: &mut Builder, board: &Board, cell: Cell) {
    let center = position(cell);
    let light = (cell.x + cell.y) % 2 == 0;
    let tint = match board.terrain(cell) {
        Some(Terrain::Pit) => {
            builder.place(
                Cuboid::new(1.0, 0.1, 1.0),
                Color::srgb(0.01, 0.01, 0.02),
                Transform::from_translation(center - Vec3::Y * 0.6),
            );
            // A safety frame makes the pit visible from above.
            for direction in Direction::ALL {
                builder.place(
                    Cuboid::new(0.96, 0.06, 0.06),
                    Color::srgb(0.85, 0.65, 0.10),
                    edge(cell, direction, 0.45, -0.03),
                );
            }
            return;
        }
        Some(Terrain::Conveyor(direction)) => {
            // A chevron: two tilted bars that meet at the front.
            for forward in [-0.24, 0.12] {
                for side in [-1.0, 1.0] {
                    let local = Transform::from_xyz(side * 0.13, 0.015, -forward)
                        .with_rotation(Quat::from_rotation_y(-side * 0.75));
                    builder.place(
                        Cuboid::new(0.38, 0.03, 0.09),
                        Color::srgb(0.95, 0.80, 0.25),
                        Transform::from_translation(center).with_rotation(orientation(direction))
                            * local,
                    );
                }
            }
            Color::srgb(0.16, 0.22, 0.34)
        }
        Some(Terrain::Workshop) => {
            for size in [Vec3::new(0.6, 0.04, 0.18), Vec3::new(0.18, 0.04, 0.6)] {
                builder.place(
                    Cuboid::from_size(size),
                    Color::srgb(0.90, 1.0, 0.92),
                    Transform::from_translation(center),
                );
            }
            Color::srgb(0.10, 0.45, 0.30)
        }
        Some(Terrain::Beacon(numero)) => {
            builder.place(
                Cylinder::new(0.42, 0.06),
                Color::srgb(0.80, 0.16, 0.18),
                Transform::from_translation(center),
            );
            builder.commands.spawn((
                SceneLabel(center),
                // Under the panels.
                GlobalZIndex(-1),
                Text::new((numero + 1).to_string()),
                TextFont::from_font_size(26.0),
                TextColor(Color::WHITE),
                TextShadow {
                    offset: Vec2::splat(1.5),
                    ..default()
                },
                Node {
                    position_type: PositionType::Absolute,
                    ..default()
                },
            ));
            Color::srgb(0.38, 0.39, 0.42)
        }
        _ if light => Color::srgb(0.34, 0.35, 0.38),
        _ => Color::srgb(0.29, 0.30, 0.33),
    };
    builder.place(
        Cuboid::new(0.96, 0.2, 0.96),
        tint,
        Transform::from_translation(center - Vec3::Y * 0.1),
    );
}

/// Pose of a part at the edge of a cell, with its length along the edge.
fn edge(cell: Cell, direction: Direction, distance: f32, height: f32) -> Transform {
    let rotation = orientation(direction);
    Transform::from_translation(position(cell) + rotation * Vec3::new(0.0, height, -distance))
        .with_rotation(rotation)
}

fn spawn_walls(builder: &mut Builder, board: &Board) {
    for cell in board.cells() {
        for direction in Direction::ALL {
            // A wall between two cells belongs to both: draw it once.
            let already_drawn = matches!(direction, Direction::North | Direction::West)
                && board.contains(cell.neighbor(direction));
            if board.has_wall(cell, direction) && !already_drawn {
                builder.place(
                    Cuboid::new(1.0, 0.45, 0.12),
                    Color::srgb(0.92, 0.90, 0.84),
                    edge(cell, direction, 0.5, 0.22),
                );
            }
        }
    }
}

fn spawn_lasers(builder: &mut Builder, board: &Board) {
    for &laser in board.lasers() {
        builder.place(
            Cuboid::new(0.3, 0.3, 0.2),
            Color::srgb(0.75, 0.10, 0.10),
            edge(laser.origin, laser.direction.opposite(), 0.36, 0.2),
        );
        // A thin line always shows the dangerous area.
        for cell in board.laser_path(laser) {
            builder.place(
                Cuboid::new(0.03, 0.02, 1.0),
                Color::srgb(1.0, 0.15, 0.15),
                Transform::from_translation(position(cell) + Vec3::Y * 0.03)
                    .with_rotation(orientation(laser.direction)),
            );
        }
    }
}

fn spawn_robots(
    commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    session: Res<Session>,
) {
    let mut builder = Builder {
        commands,
        meshes: &mut meshes,
        materials: &mut materials,
    };
    let dark = Color::srgb(0.10, 0.10, 0.12);
    for (index, robot) in session.game.robots().iter().enumerate() {
        let tint = color(index);
        // Each robot has its own chassis.
        let chassis: Mesh = match index {
            0 => Cylinder::new(0.27, 0.26).mesh().resolution(6).into(),
            1 => Cuboid::new(0.40, 0.26, 0.54).into(),
            2 => Cylinder::new(0.26, 0.34).into(),
            _ => Torus::new(0.12, 0.29).into(),
        };
        let mut parts = vec![
            builder.part(chassis, tint, Transform::from_xyz(0.0, 0.25, 0.0)),
            // The white arrow shows the front.
            builder.part(
                Cone::new(0.13, 0.24).mesh().resolution(3),
                Color::WHITE,
                Transform::from_xyz(0.0, 0.46, -0.24)
                    .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
            ),
        ];
        // The barrel of the laser.
        parts.push(
            builder.part(
                Cylinder::new(0.05, 0.22),
                dark,
                Transform::from_xyz(0.0, BEAM_HEIGHT, -0.36)
                    .with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
            ),
        );
        for side in [-0.29, 0.29] {
            parts.push(builder.part(
                Cuboid::new(0.12, 0.18, 0.60),
                dark,
                Transform::from_xyz(side, 0.10, 0.0),
            ));
        }
        if index == PLAYER {
            parts.push(builder.part(
                Torus::new(0.42, 0.47),
                Color::WHITE,
                Transform::from_xyz(0.0, 0.03, 0.0),
            ));
        }
        builder
            .commands
            .spawn((RobotModel(index), pose(robot), Visibility::default()))
            .with_children(|parent| {
                for part in parts {
                    parent.spawn(part);
                }
            });
    }
}

fn resize_labels(layout: Res<Layout>, mut labels: Query<&mut TextFont, With<SceneLabel>>) {
    for mut font in &mut labels {
        *font = TextFont::from_font_size((layout.cell * 0.55).clamp(12.0, 28.0));
    }
}

fn place_labels(
    camera: Single<(&Camera, &GlobalTransform), With<MainCamera>>,
    models: Query<&Transform, With<RobotModel>>,
    mut labels: Query<(&SceneLabel, &ComputedNode, &mut Node, &mut Visibility)>,
) {
    let (camera, pose) = *camera;
    for (label, size, mut node, mut visibility) in &mut labels {
        // The text is drawn over the scene, so it would cover a robot.
        let covered = models
            .iter()
            .any(|model| model.translation.distance(label.0) < 0.6);
        // There is no point on the screen when the label is behind the camera.
        let point = camera.world_to_viewport(pose, label.0).ok();
        visibility.set_if_neq(if covered || point.is_none() {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
        if let Some(point) = point {
            let corner = point - size.size() * size.inverse_scale_factor() / 2.0;
            node.left = px(corner.x);
            node.top = px(corner.y);
        }
    }
}
