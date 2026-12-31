//! The current game and the program that the player prepares.

use bevy::prelude::*;
use rules::{Board, Game, GameEvent, Order, Plan, Program, STEPS, bot};
// The standard clock panics on the web. Elsewhere, this is the standard clock.
use web_time::{SystemTime, UNIX_EPOCH};

/// The player is always the first robot.
pub const PLAYER: usize = 0;
pub const NAMES: [&str; 4] = ["Boulon", "Clavette", "Piston", "Rondelle"];
const BOARD: &str = include_str!("../assets/boards/north_workshop.txt");

pub fn color(robot: usize) -> Color {
    [
        Color::srgb(0.98, 0.62, 0.12),
        Color::srgb(0.25, 0.72, 0.95),
        Color::srgb(0.55, 0.85, 0.35),
        Color::srgb(0.85, 0.45, 0.90),
    ][robot % 4]
}

#[derive(States, Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Phase {
    #[default]
    Programming,
    Running,
    Finished,
}

#[derive(Resource)]
pub struct Session {
    pub game: Game,
    /// For each step, index of the chosen card in the hand.
    pub choices: [Option<usize>; STEPS],
    /// The robot of the player goes out of service after this turn.
    pub shut_down: bool,
}

/// Requests a new game.
#[derive(Message)]
pub struct NewGame;

/// A turn has just been computed and must be animated.
#[derive(Message)]
pub struct TurnPlayed {
    pub program: Program,
    pub events: Vec<GameEvent>,
}

impl Session {
    fn new() -> Self {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |duration| duration.as_nanos() as u64);
        let board = Board::parse(BOARD).expect("the bundled board is valid");
        Self {
            game: Game::new(board, NAMES.len(), seed),
            choices: [None; STEPS],
            shut_down: false,
        }
    }

    pub fn hand(&self) -> &[Order] {
        self.game.hand(PLAYER)
    }

    /// Order that damage blocks on this step.
    pub fn locked(&self, step: usize) -> Option<Order> {
        self.game.robots()[PLAYER].locked[step]
    }

    /// The robot of the player repairs itself and skips this turn.
    pub fn is_down(&self) -> bool {
        self.game.robots()[PLAYER].down
    }

    /// Order of a step: blocked, or chosen in the hand.
    pub fn order(&self, step: usize) -> Option<Order> {
        self.locked(step)
            .or_else(|| self.choices[step].map(|card| self.hand()[card]))
    }

    /// Puts a card on the first free step, or takes it back.
    pub fn toggle_card(&mut self, card: usize) {
        if card >= self.hand().len() {
            return;
        }
        if let Some(step) = self.choices.iter().position(|&c| c == Some(card)) {
            self.choices[step] = None;
        } else if let Some(step) = (0..STEPS).find(|&e| self.order(e).is_none()) {
            self.choices[step] = Some(card);
        }
    }

    pub fn take_back_last(&mut self) {
        if let Some(choice) = self.choices.iter_mut().rev().find(|c| c.is_some()) {
            *choice = None;
        }
    }

    pub fn is_ready(&self) -> bool {
        self.is_down() || (0..STEPS).all(|step| self.order(step).is_some())
    }

    /// Adds the programs of the bots and plays the turn.
    pub fn launch(&mut self) -> Option<TurnPlayed> {
        if !self.is_ready() {
            return None;
        }
        let program = std::array::from_fn(|step| self.order(step));
        let plans: Vec<Plan> = (0..self.game.robots().len())
            .map(|robot| match robot {
                PLAYER => Plan {
                    program,
                    shut_down: self.shut_down,
                },
                _ => bot::choose(&self.game, robot),
            })
            .collect();
        match self.game.play_turn(&plans) {
            Ok(events) => {
                self.choices = [None; STEPS];
                self.shut_down = false;
                Some(TurnPlayed { program, events })
            }
            Err(error) => {
                error!("turn rejected: {error}");
                None
            }
        }
    }
}

pub struct SessionPlugin;

impl Plugin for SessionPlugin {
    fn build(&self, app: &mut App) {
        app.init_state::<Phase>()
            .insert_resource(Session::new())
            .add_message::<NewGame>()
            .add_message::<TurnPlayed>()
            .add_systems(PreUpdate, restart);
    }
}

fn restart(
    mut requests: MessageReader<NewGame>,
    mut session: ResMut<Session>,
    mut phase: ResMut<NextState<Phase>>,
) {
    if requests.read().count() > 0 {
        *session = Session::new();
        phase.set(Phase::Programming);
    }
}
