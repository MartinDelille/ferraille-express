//! Plays the events of a turn one by one.

use std::collections::VecDeque;

use bevy::prelude::*;
use rules::{GameEvent, MAX_DAMAGE, Program, Robot, STEPS, Shot};

use crate::camera::{Chase, ViewSettings};
use crate::scene::{RobotModel, orientation, pose, position};
use crate::session::{self, NAMES, NewGame, Phase, Session, TurnPlayed};

/// Speed factor when the camera follows a robot: a close view looks faster.
const CLOSE_SPEED: f32 = 0.7;
/// Height of the barrel of a robot.
pub const BEAM_HEIGHT: f32 = 0.30;
const LOG_LINES: usize = 9;

/// What the interface shows. During the animation, the game is already one
/// turn ahead, so the interface does not read the robots of the game.
#[derive(Resource)]
pub struct Dashboard {
    pub robots: Vec<Robot>,
    pub priority: usize,
    pub turn: usize,
    pub step: Option<usize>,
    /// The robot that moves, or the last one that moved.
    pub active_robot: Option<usize>,
    pub program: Program,
    pub log: VecDeque<String>,
}

impl Dashboard {
    fn new(session: &Session) -> Self {
        Self {
            robots: session.game.robots().to_vec(),
            priority: session.game.priority(),
            turn: session.game.turn(),
            step: None,
            active_robot: None,
            program: [None; STEPS],
            log: VecDeque::new(),
        }
    }

    fn push_line(&mut self, line: String) {
        self.log.push_back(line);
        if self.log.len() > LOG_LINES {
            self.log.pop_front();
        }
    }
}

struct Current {
    event: GameEvent,
    elapsed: f32,
    duration: f32,
    starts: Vec<Transform>,
}

#[derive(Resource, Default)]
struct Playback {
    queue: VecDeque<GameEvent>,
    current: Option<Current>,
}

/// Moves the robots. The camera moves after it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct AnimateTurn;

/// Beam visible during a shot.
#[derive(Component)]
struct Beam;

pub struct AnimationPlugin;

impl Plugin for AnimationPlugin {
    fn build(&self, app: &mut App) {
        let dashboard = Dashboard::new(app.world().resource::<Session>());
        app.insert_resource(dashboard)
            .init_resource::<Playback>()
            .add_systems(PreUpdate, reset)
            .add_systems(
                Update,
                (load_turn, animate.run_if(in_state(Phase::Running)))
                    .chain()
                    .in_set(AnimateTurn),
            );
    }
}

fn reset(
    mut requests: MessageReader<NewGame>,
    session: Res<Session>,
    mut dashboard: ResMut<Dashboard>,
    mut playback: ResMut<Playback>,
    mut models: Query<(&RobotModel, &mut Transform)>,
) {
    // `restart` reads the same request: wait until the game is new.
    if !session.is_changed() || requests.read().count() == 0 {
        return;
    }
    *dashboard = Dashboard::new(&session);
    *playback = Playback::default();
    for (model, mut transform) in &mut models {
        *transform = pose(&session.game.robots()[model.0]);
    }
}

fn load_turn(
    mut turns: MessageReader<TurnPlayed>,
    mut dashboard: ResMut<Dashboard>,
    mut playback: ResMut<Playback>,
) {
    for turn in turns.read() {
        dashboard.program = turn.program;
        dashboard.log.clear();
        // The camera flies to the first robot that plays, before the turn starts.
        dashboard.active_robot = turn
            .events
            .iter()
            .find_map(|event| active_robot(event, None));
        playback.queue.extend(turn.events.iter().cloned());
    }
}

fn duration(event: &GameEvent) -> f32 {
    match event {
        GameEvent::Step(_) => 0.35,
        GameEvent::OrderPlayed { .. } => 0.25,
        GameEvent::Move(_) | GameEvent::Rotation { .. } => 0.28,
        GameEvent::Conveyor(_) | GameEvent::Respawn { .. } => 0.40,
        GameEvent::Lasers(_) | GameEvent::Fall { .. } | GameEvent::Destroyed { .. } => 0.55,
        GameEvent::Blocked { .. } => 0.20,
        GameEvent::Beacon { .. } | GameEvent::Victory { .. } => 0.60,
        GameEvent::ShutDown { .. } => 0.45,
        GameEvent::Damage { .. } | GameEvent::Repair { .. } => 0.25,
    }
}

#[expect(clippy::too_many_arguments, reason = "every parameter comes from Bevy")]
fn animate(
    mut commands: Commands,
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    session: Res<Session>,
    chase: Res<Chase>,
    view: Res<ViewSettings>,
    mut dashboard: ResMut<Dashboard>,
    mut playback: ResMut<Playback>,
    mut phase: ResMut<NextState<Phase>>,
    mut models: Query<(&RobotModel, &mut Transform)>,
    beams: Query<Entity, With<Beam>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if chase.is_on_the_way() {
        return;
    }
    if playback.current.is_none() {
        let Some(event) = playback.queue.pop_front() else {
            // End of the turn: the dashboard catches up with the real game state.
            let log = std::mem::take(&mut dashboard.log);
            *dashboard = Dashboard::new(&session);
            dashboard.log = log;
            phase.set(match session.game.winner() {
                Some(_) => Phase::Finished,
                None => Phase::Programming,
            });
            return;
        };
        record(&mut dashboard, &event);
        let mut starts = vec![Transform::IDENTITY; dashboard.robots.len()];
        for (model, transform) in &models {
            starts[model.0] = *transform;
        }
        playback.current = Some(Current {
            duration: duration(&event),
            event,
            elapsed: 0.0,
            starts,
        });
        // The camera first moves to the robot of this event, if it changes.
        return;
    }

    let Some(current) = &mut playback.current else {
        return;
    };
    if let (GameEvent::Lasers(shots), 0.0) = (&current.event, current.elapsed) {
        for shot in shots {
            let tint = shot
                .shooter
                .map_or(Color::srgb(1.0, 0.25, 0.20), session::color);
            commands.spawn((
                Beam,
                Mesh3d(meshes.add(beam_shape(shot))),
                MeshMaterial3d(materials.add(StandardMaterial {
                    base_color: tint,
                    unlit: true,
                    ..default()
                })),
                Transform::from_translation(
                    (position(shot.start) + position(shot.end)) / 2.0 + Vec3::Y * BEAM_HEIGHT,
                ),
            ));
        }
    }
    let close = if chase.is_close() { CLOSE_SPEED } else { 1.0 };
    let speed = close * view.speed(&keys);
    current.elapsed += time.delta_secs() * speed;
    let progress = (current.elapsed / current.duration).min(1.0);
    for (model, mut transform) in &mut models {
        apply_motion(
            &current.event,
            model.0,
            &current.starts[model.0],
            progress,
            &mut transform,
        );
    }
    if progress >= 1.0 {
        playback.current = None;
        for beam in &beams {
            commands.entity(beam).despawn();
        }
    }
}

fn beam_shape(shot: &Shot) -> Cuboid {
    let (start, end) = (shot.start, shot.end);
    let length = |a: i32, b: i32| {
        if a == b {
            0.08
        } else {
            (a - b).abs() as f32 + 0.6
        }
    };
    Cuboid::new(length(start.x, end.x), 0.08, length(start.y, end.y))
}

/// Moves a robot during an event, for a progress between 0 and 1.
fn apply_motion(
    event: &GameEvent,
    robot: usize,
    start: &Transform,
    progress: f32,
    transform: &mut Transform,
) {
    let smooth = progress * progress * (3.0 - 2.0 * progress);
    match event {
        GameEvent::Move(cells) | GameEvent::Conveyor(cells) => {
            if let Some((_, cell)) = cells.iter().find(|(r, _)| *r == robot) {
                transform.translation = start.translation.lerp(position(*cell), smooth);
            }
        }
        GameEvent::Rotation {
            robot: r,
            direction,
        } if *r == robot => {
            transform.rotation = start.rotation.slerp(orientation(*direction), smooth);
        }
        GameEvent::Blocked { robot: r } if *r == robot => {
            // Small shake against the wall, which ends in place.
            let shake = (progress * std::f32::consts::TAU).sin() * 0.05;
            transform.translation = start.translation + Vec3::X * shake;
            if progress >= 1.0 {
                transform.translation = start.translation;
            }
        }
        GameEvent::Fall { robot: r } if *r == robot => {
            transform.translation.y = -3.0 * progress * progress;
            transform.scale = Vec3::splat(1.0 - progress);
        }
        GameEvent::Destroyed { robot: r } if *r == robot => {
            // The robot spins, grows a little and disappears.
            transform.rotation = start.rotation * Quat::from_rotation_y(progress * 9.0);
            transform.scale = Vec3::splat((1.0 + progress) * (1.0 - progress * progress));
            if progress >= 1.0 {
                transform.rotation = start.rotation;
            }
        }
        GameEvent::Respawn { robot: r, cell, .. } if *r == robot => {
            transform.translation = position(*cell);
            transform.scale = Vec3::splat(smooth);
        }
        _ => {}
    }
}

/// The robot to watch during an event.
fn active_robot(event: &GameEvent, current: Option<usize>) -> Option<usize> {
    match event {
        GameEvent::OrderPlayed { robot, .. }
        | GameEvent::ShutDown { robot }
        | GameEvent::Fall { robot }
        | GameEvent::Destroyed { robot }
        | GameEvent::Beacon { robot, .. }
        | GameEvent::Respawn { robot, .. }
        | GameEvent::Victory { robot } => Some(*robot),
        // Conveyors move several robots at once: change only if necessary.
        GameEvent::Conveyor(cells) if !cells.iter().any(|(r, _)| Some(*r) == current) => {
            cells.first().map(|(robot, _)| *robot).or(current)
        }
        // From behind the robot that fires, the target is visible too.
        GameEvent::Lasers(shots) => {
            let hits = || shots.iter().filter(|shot| shot.target.is_some());
            hits()
                .find_map(|shot| shot.shooter)
                .or_else(|| hits().find_map(|shot| shot.target))
                .or(current)
        }
        _ => current,
    }
}

/// Updates the dashboard and the log at the start of an event.
fn record(dashboard: &mut Dashboard, event: &GameEvent) {
    dashboard.active_robot = active_robot(event, dashboard.active_robot);
    match event {
        GameEvent::Step(step) => {
            dashboard.step = Some(*step);
            dashboard.push_line(format!("— Étape {} —", step + 1));
        }
        GameEvent::OrderPlayed { robot, order } => {
            dashboard.push_line(format!("{} : {}", NAMES[*robot], order.name()));
        }
        GameEvent::ShutDown { robot } => {
            dashboard.robots[*robot].damage = 0;
            dashboard.push_line(format!("{} est hors service et se répare", NAMES[*robot]));
        }
        GameEvent::Damage { robot, damage } => {
            dashboard.robots[*robot].damage = *damage;
            dashboard.push_line(format!(
                "{} touché : dégâts {damage}/{MAX_DAMAGE}",
                NAMES[*robot]
            ));
        }
        GameEvent::Destroyed { robot } => {
            dashboard.robots[*robot].active = false;
            dashboard.push_line(format!("{} est détruit !", NAMES[*robot]));
        }
        GameEvent::Fall { robot } => {
            dashboard.robots[*robot].active = false;
            dashboard.push_line(format!("{} tombe !", NAMES[*robot]));
        }
        GameEvent::Repair { robot, damage } => {
            dashboard.robots[*robot].damage = *damage;
            dashboard.push_line(format!("{} se répare", NAMES[*robot]));
        }
        GameEvent::Beacon { robot, beacons } => {
            dashboard.robots[*robot].beacons = *beacons;
            dashboard.push_line(format!("{} valide la balise {beacons}", NAMES[*robot]));
        }
        GameEvent::Respawn { robot, damage, .. } => {
            dashboard.robots[*robot].active = true;
            dashboard.robots[*robot].damage = *damage;
            dashboard.push_line(format!("{} revient en jeu", NAMES[*robot]));
        }
        GameEvent::Victory { robot } => {
            dashboard.push_line(format!("{} gagne la course !", NAMES[*robot]));
        }
        GameEvent::Move(_)
        | GameEvent::Blocked { .. }
        | GameEvent::Rotation { .. }
        | GameEvent::Conveyor(_)
        | GameEvent::Lasers(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rules::Cell;

    #[test]
    fn camera_watches_the_robot_that_moves() {
        let cell = Cell { x: 0, y: 0 };
        let order = GameEvent::OrderPlayed {
            robot: 2,
            order: rules::Order::Nudge,
        };
        assert_eq!(active_robot(&order, Some(0)), Some(2));
        // A pushed robot does not take the camera from the robot that pushes.
        let push = GameEvent::Move(vec![(2, cell), (1, cell)]);
        assert_eq!(active_robot(&push, Some(2)), Some(2));
        let conveyor = GameEvent::Conveyor(vec![(1, cell), (3, cell)]);
        assert_eq!(active_robot(&conveyor, Some(3)), Some(3));
        assert_eq!(active_robot(&conveyor, Some(0)), Some(1));
        let shot = |shooter, target| Shot {
            shooter,
            start: cell,
            end: cell,
            target,
        };
        let board = shot(None, Some(1));
        let robot = shot(Some(3), Some(2));
        let miss = shot(Some(0), None);
        let lasers = GameEvent::Lasers(vec![board, miss, robot]);
        assert_eq!(active_robot(&lasers, Some(0)), Some(3));
        let lasers = GameEvent::Lasers(vec![board, miss]);
        assert_eq!(active_robot(&lasers, Some(0)), Some(1));
    }
}
