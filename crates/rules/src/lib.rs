//! Rules of Ferraille Express, in pure Rust.
//!
//! This crate knows nothing about the display. A game takes programs and
//! returns a list of [`GameEvent`] that the application can animate.

pub mod board;
pub mod bot;
pub mod cards;
pub mod game;
pub mod rng;

pub use board::{Board, Cell, Direction, Terrain};
pub use cards::Order;
pub use game::{Game, GameEvent, Plan, Program, ProgramError, Robot, Shot};

/// Number of cards dealt to an intact robot. Each damage point removes one.
pub const HAND_SIZE: usize = 9;
/// Number of steps in a program.
pub const STEPS: usize = 5;
/// Damage that a robot can take. The next point destroys it.
pub const MAX_DAMAGE: u8 = 9;
/// Damage of a robot that comes back after a fall or a destruction.
pub const RESPAWN_DAMAGE: u8 = 2;
