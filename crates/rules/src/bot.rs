//! The bot: it tries every program that its hand allows.

use crate::STEPS;
use crate::board::Board;
use crate::cards::Order;
use crate::game::{Game, Program, Robot, Simulation};
use crate::rng::Rng;

/// Chooses a program for a robot. The bot assumes that it is alone on the
/// board: it knows only its own hand, so pushes surprise it.
pub fn choose(game: &Game, robot: usize) -> Program {
    let mut search = Search {
        board: game.board(),
        broken: game.robots()[robot].broken,
        attempt: [None; STEPS],
        best: None,
    };
    let mut hand = game.hand(robot).to_vec();
    let mut start = game.robots()[robot].clone();
    start.broken = [false; STEPS];
    search.explore(0, &start, 0, &mut hand);
    search.best.expect("a hand always fills a program").1
}

struct Search<'a> {
    board: &'a Board,
    broken: [bool; STEPS],
    attempt: Program,
    best: Option<(i64, Program)>,
}

impl Search<'_> {
    fn explore(&mut self, step: usize, robot: &Robot, damage: i64, hand: &mut Vec<Order>) {
        if step == STEPS {
            let cost = self.cost(robot, damage);
            if self.best.is_none_or(|(best, _)| cost < best) {
                self.best = Some((cost, self.attempt));
            }
            return;
        }
        if self.broken[step] {
            self.attempt[step] = None;
            self.simulate(step, robot, damage, hand);
            return;
        }
        for i in 0..hand.len() {
            // Two identical cards give the same program.
            if hand[..i].contains(&hand[i]) {
                continue;
            }
            let order = hand.remove(i);
            self.attempt[step] = Some(order);
            self.simulate(step, robot, damage, hand);
            hand.insert(i, order);
        }
    }

    fn simulate(&mut self, step: usize, robot: &Robot, damage: i64, hand: &mut Vec<Order>) {
        let mut next = robot.clone();
        next.damage = 0;
        let finished = robot.beacons == self.board.beacons().len();
        if robot.active && !finished {
            let mut simulation = Simulation::new(self.board, vec![next], Rng::new(0));
            let won = simulation.play_step(&[self.attempt[step]], 0).is_some();
            next = simulation.robots.remove(0);
            // An early win is better than a late win.
            let delay = if won { step as i64 } else { 0 };
            let damage = damage + i64::from(next.damage) + delay;
            self.explore(step + 1, &next, damage, hand);
        } else {
            self.explore(step + 1, &next, damage, hand);
        }
    }

    /// The lower the cost, the better the program.
    fn cost(&self, robot: &Robot, damage: i64) -> i64 {
        let mut cost = damage * 12 - robot.beacons as i64 * 1000;
        if !robot.active {
            return cost + 600;
        }
        if robot.beacons < self.board.beacons().len() {
            cost += i64::from(self.board.distance(robot.cell, robot.beacons)) * 10;
            // At equal distance, prefer a robot that faces the right way.
            let ahead = robot.cell.neighbor(robot.direction);
            let here = self.board.distance(robot.cell, robot.beacons);
            if self.board.has_wall(robot.cell, robot.direction)
                || self.board.distance(ahead, robot.beacons) >= here
            {
                cost += 8;
            }
        }
        cost
    }
}
