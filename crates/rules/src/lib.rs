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
pub use game::{Game, GameEvent, Program, ProgramError, Robot};

/// Number of cards dealt to each robot every turn.
pub const HAND_SIZE: usize = 9;
/// Number of steps in a program.
pub const STEPS: usize = 5;
/// Number of damage points that causes a breakdown.
pub const BREAKDOWN_THRESHOLD: u8 = 3;
