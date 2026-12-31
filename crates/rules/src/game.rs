//! The state of a game and the sequence of a turn.

use std::fmt;

use crate::board::{Board, Cell, Direction, Laser, Terrain};
use crate::cards::{Order, deck};
use crate::rng::Rng;
use crate::{HAND_SIZE, MAX_DAMAGE, RESPAWN_DAMAGE, STEPS};

/// One order per step. The program of a robot out of service is empty.
pub type Program = [Option<Order>; STEPS];

/// What a robot decides for a turn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub program: Program,
    /// Goes out of service for the whole next turn, to repair all the damage.
    pub shut_down: bool,
}

impl From<Program> for Plan {
    fn from(program: Program) -> Self {
        Self {
            program,
            shut_down: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Robot {
    pub cell: Cell,
    pub direction: Direction,
    /// Number of validated beacons. It is also the index of the next one.
    pub beacons: usize,
    pub damage: u8,
    /// Orders that damage blocks on their step: they play again each turn.
    pub locked: Program,
    /// Out of service for the turn to program: no order and no shot.
    pub down: bool,
    /// Cell where the robot comes back after a fall or a destruction.
    pub respawn: Cell,
    /// False between a fall or a destruction and the end of the turn.
    pub active: bool,
}

impl Robot {
    pub fn new(cell: Cell, direction: Direction) -> Self {
        Self {
            cell,
            direction,
            beacons: 0,
            damage: 0,
            locked: [None; STEPS],
            down: false,
            respawn: cell,
            active: true,
        }
    }

    /// From the fifth point, each damage point blocks one more step, starting
    /// with the last one.
    pub fn is_step_locked(&self, step: usize) -> bool {
        step + usize::from(self.damage) >= usize::from(MAX_DAMAGE)
    }

    fn hand_size(&self) -> usize {
        if self.down {
            0
        } else {
            HAND_SIZE.saturating_sub(self.damage.into())
        }
    }
}

/// A laser beam, from the first cell to the last one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shot {
    /// The robot that fires, or nothing for a laser of the board.
    pub shooter: Option<usize>,
    pub start: Cell,
    pub end: Cell,
    pub target: Option<usize>,
}

/// What happens during a turn, in order. Robots are indices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GameEvent {
    Step(usize),
    OrderPlayed {
        robot: usize,
        order: Order,
    },
    /// The robot is out of service for this turn and has no more damage.
    ShutDown {
        robot: usize,
    },
    /// One move: the first robot advances, the others are pushed.
    Move(Vec<(usize, Cell)>),
    Blocked {
        robot: usize,
    },
    Rotation {
        robot: usize,
        direction: Direction,
    },
    Conveyor(Vec<(usize, Cell)>),
    /// All the beams of a step, when at least one hits a robot.
    Lasers(Vec<Shot>),
    Damage {
        robot: usize,
        damage: u8,
    },
    Destroyed {
        robot: usize,
    },
    Fall {
        robot: usize,
    },
    Repair {
        robot: usize,
        damage: u8,
    },
    Beacon {
        robot: usize,
        beacons: usize,
    },
    Respawn {
        robot: usize,
        cell: Cell,
        damage: u8,
    },
    Victory {
        robot: usize,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProgramError {
    GameOver,
    ProgramCount,
    EmptyStep { robot: usize, step: usize },
    LockedStep { robot: usize, step: usize },
    OutOfService { robot: usize },
    MissingCard { robot: usize, order: Order },
}

impl fmt::Display for ProgramError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::GameOver => write!(f, "the game is over"),
            Self::ProgramCount => write!(f, "one program per robot is required"),
            Self::EmptyStep { robot, step } => {
                write!(f, "robot {robot}: step {} is empty", step + 1)
            }
            Self::LockedStep { robot, step } => {
                write!(f, "robot {robot}: step {} is locked", step + 1)
            }
            Self::OutOfService { robot } => {
                write!(f, "robot {robot} is out of service")
            }
            Self::MissingCard { robot, order } => {
                write!(f, "robot {robot}: not enough \"{}\" cards", order.name())
            }
        }
    }
}

impl std::error::Error for ProgramError {}

/// The robots moving on a board. The bots also use it to simulate their
/// program, without a log: the rules exist only here.
pub(crate) struct Simulation<'a> {
    pub board: &'a Board,
    pub robots: Vec<Robot>,
    pub log: Option<Vec<GameEvent>>,
}

impl<'a> Simulation<'a> {
    pub fn new(board: &'a Board, robots: Vec<Robot>) -> Self {
        Self {
            board,
            robots,
            log: None,
        }
    }

    fn record(&mut self, event: impl FnOnce() -> GameEvent) {
        if let Some(log) = &mut self.log {
            log.push(event());
        }
    }

    /// Plays one step. `orders` has one element per robot.
    /// Returns the index of the winner, if there is one.
    pub fn play_step(&mut self, orders: &[Option<Order>], priority: usize) -> Option<usize> {
        let count = self.robots.len();
        let mut queue: Vec<(usize, Order)> = Vec::with_capacity(count);
        for rank in 0..count {
            let robot = (priority + rank) % count;
            if let (true, Some(order)) = (self.robots[robot].active, orders[robot]) {
                queue.push((robot, order));
            }
        }
        // The sort is stable: at equal speed, the priority order remains.
        queue.sort_by_key(|&(_, order)| std::cmp::Reverse(order.speed()));
        for (robot, order) in queue {
            if self.robots[robot].active {
                self.execute(robot, order);
            }
        }
        self.run_conveyors();
        self.fire_lasers();
        self.visit_cells()
    }

    fn execute(&mut self, robot: usize, order: Order) {
        self.record(|| GameEvent::OrderPlayed { robot, order });
        let direction = self.robots[robot].direction;
        match order {
            Order::FullThrottle => self.advance(robot, direction, 3),
            Order::Cruise => self.advance(robot, direction, 2),
            Order::Nudge => self.advance(robot, direction, 1),
            Order::SlideLeft => self.advance(robot, direction.left(), 1),
            Order::SlideRight => self.advance(robot, direction.right(), 1),
            Order::Retreat => self.advance(robot, direction.opposite(), 1),
            Order::PivotLeft => self.face(robot, direction.left()),
            Order::PivotRight => self.face(robot, direction.right()),
            Order::UTurn => self.face(robot, direction.opposite()),
        }
    }

    fn face(&mut self, robot: usize, direction: Direction) {
        self.robots[robot].direction = direction;
        self.record(|| GameEvent::Rotation { robot, direction });
    }

    fn occupant(&self, cell: Cell) -> Option<usize> {
        self.robots.iter().position(|r| r.active && r.cell == cell)
    }

    fn advance(&mut self, robot: usize, direction: Direction, moves: usize) {
        for _ in 0..moves {
            if !self.robots[robot].active {
                return;
            }
            // The line starts at the active robot and ends before the first free cell.
            let mut queue = vec![robot];
            let mut cell = self.robots[robot].cell;
            loop {
                if self.board.has_wall(cell, direction) {
                    self.record(|| GameEvent::Blocked { robot });
                    return;
                }
                cell = cell.neighbor(direction);
                match self.occupant(cell) {
                    Some(pushed) => queue.push(pushed),
                    None => break,
                }
            }
            for &r in &queue {
                self.robots[r].cell = self.robots[r].cell.neighbor(direction);
            }
            self.record_cells(&queue, GameEvent::Move);
            self.check_falls(&queue);
        }
    }

    fn record_cells(&mut self, queue: &[usize], make: fn(Vec<(usize, Cell)>) -> GameEvent) {
        if self.log.is_some() {
            let cells = queue.iter().map(|&r| (r, self.robots[r].cell)).collect();
            self.record(|| make(cells));
        }
    }

    fn check_falls(&mut self, queue: &[usize]) {
        for &robot in queue {
            if self.board.is_deadly(self.robots[robot].cell) {
                self.robots[robot].active = false;
                self.record(|| GameEvent::Fall { robot });
            }
        }
    }

    fn run_conveyors(&mut self) {
        let mut targets: Vec<Cell> = self.robots.iter().map(|r| r.cell).collect();
        for (target, robot) in targets.iter_mut().zip(&self.robots) {
            if let (true, Some(Terrain::Conveyor(direction))) =
                (robot.active, self.board.terrain(robot.cell))
                && !self.board.has_wall(robot.cell, direction)
            {
                *target = robot.cell.neighbor(direction);
            }
        }
        // A stopped robot can block another one: repeat until nothing changes.
        loop {
            let stopped: Vec<usize> = (0..targets.len())
                .filter(|&i| {
                    let robot = &self.robots[i];
                    targets[i] != robot.cell
                        && self.robots.iter().enumerate().any(|(j, other)| {
                            let swap = targets[j] == robot.cell && targets[i] == other.cell;
                            j != i && other.active && (targets[j] == targets[i] || swap)
                        })
                })
                .collect();
            if stopped.is_empty() {
                break;
            }
            for i in stopped {
                targets[i] = self.robots[i].cell;
            }
        }
        let moving: Vec<usize> = (0..targets.len())
            .filter(|&i| targets[i] != self.robots[i].cell)
            .collect();
        if moving.is_empty() {
            return;
        }
        for &i in &moving {
            self.robots[i].cell = targets[i];
        }
        self.record_cells(&moving, GameEvent::Conveyor);
        self.check_falls(&moving);
    }

    /// The lasers of the board and of the robots fire at the same time.
    fn fire_lasers(&mut self) {
        let mut shots = Vec::new();
        for &laser in self.board.lasers() {
            shots.push(self.shoot(None, laser));
        }
        for (index, robot) in self.robots.iter().enumerate() {
            if robot.active && !robot.down {
                let laser = Laser {
                    origin: robot.cell,
                    direction: robot.direction,
                };
                shots.push(self.shoot(Some(index), laser));
            }
        }
        // A shot without a target changes nothing, so do not animate it.
        let targets: Vec<usize> = shots.iter().filter_map(|shot| shot.target).collect();
        if targets.is_empty() {
            return;
        }
        self.record(|| GameEvent::Lasers(shots));
        for robot in targets {
            self.damage_robot(robot);
        }
    }

    /// Follows a beam up to the first robot or wall.
    fn shoot(&self, shooter: Option<usize>, laser: Laser) -> Shot {
        let mut shot = Shot {
            shooter,
            start: laser.origin,
            end: laser.origin,
            target: None,
        };
        // A robot does not hit itself.
        let skipped = usize::from(shooter.is_some());
        for cell in self.board.laser_path(laser).skip(skipped) {
            shot.end = cell;
            shot.target = self.occupant(cell);
            if shot.target.is_some() {
                break;
            }
        }
        shot
    }

    fn damage_robot(&mut self, robot: usize) {
        let state = &mut self.robots[robot];
        // Another beam of the same step can already have destroyed it.
        if !state.active {
            return;
        }
        if state.damage == MAX_DAMAGE {
            state.active = false;
            self.record(|| GameEvent::Destroyed { robot });
            return;
        }
        state.damage += 1;
        let damage = state.damage;
        self.record(|| GameEvent::Damage { robot, damage });
    }

    fn visit_cells(&mut self) -> Option<usize> {
        for robot in 0..self.robots.len() {
            let state = &mut self.robots[robot];
            if !state.active {
                continue;
            }
            match self.board.terrain(state.cell) {
                Some(Terrain::Workshop) if state.damage > 0 => {
                    state.damage -= 1;
                    let damage = state.damage;
                    self.record(|| GameEvent::Repair { robot, damage });
                }
                Some(Terrain::Beacon(numero)) if numero == state.beacons => {
                    state.beacons += 1;
                    state.respawn = state.cell;
                    let beacons = state.beacons;
                    self.record(|| GameEvent::Beacon { robot, beacons });
                    if beacons == self.board.beacons().len() {
                        self.record(|| GameEvent::Victory { robot });
                        return Some(robot);
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn respawn_robots(&mut self) {
        for robot in 0..self.robots.len() {
            if self.robots[robot].active {
                continue;
            }
            let respawn = self.robots[robot].respawn;
            let cell = self
                .board
                .cells()
                .filter(|&c| !self.board.is_deadly(c) && self.occupant(c).is_none())
                .min_by_key(|c| (c.x - respawn.x).abs() + (c.y - respawn.y).abs())
                .expect("a board has more free cells than robots");
            self.robots[robot].cell = cell;
            self.robots[robot].active = true;
            self.robots[robot].damage = RESPAWN_DAMAGE;
            self.record(|| GameEvent::Respawn {
                robot,
                cell,
                damage: RESPAWN_DAMAGE,
            });
        }
    }
}

#[derive(Clone, Debug)]
pub struct Game {
    board: Board,
    robots: Vec<Robot>,
    hands: Vec<Vec<Order>>,
    rng: Rng,
    priority: usize,
    turn: usize,
    winner: Option<usize>,
}

impl Game {
    /// Draws the starting places at random, facing north, and deals.
    ///
    /// # Panics
    ///
    /// If the board has too few starts or the deck has too few cards.
    pub fn new(board: Board, count: usize, seed: u64) -> Self {
        assert!(
            (1..=board.starts().len()).contains(&count) && count * HAND_SIZE <= deck().len(),
            "impossible number of robots: {count}"
        );
        let mut rng = Rng::new(seed);
        // Some places are closer to the first beacon.
        let mut starts = board.starts().to_vec();
        rng.shuffle(&mut starts);
        let robots = starts[..count]
            .iter()
            .map(|&cell| Robot::new(cell, Direction::North))
            .collect();
        let mut game = Self {
            board,
            robots,
            hands: Vec::new(),
            rng,
            priority: 0,
            turn: 1,
            winner: None,
        };
        game.deal();
        game
    }

    /// Shuffles all the cards that are not locked and gives the new hands.
    fn deal(&mut self) {
        let mut deck = deck();
        for order in self.robots.iter().flat_map(|r| r.locked).flatten() {
            if let Some(card) = deck.iter().position(|&c| c == order) {
                deck.swap_remove(card);
            }
        }
        self.rng.shuffle(&mut deck);
        for robot in &mut self.robots {
            // A robot damaged while it is out of service has no order to
            // block: a random card takes the place.
            for step in 0..STEPS {
                if !robot.down && robot.is_step_locked(step) && robot.locked[step].is_none() {
                    robot.locked[step] = deck.pop();
                }
            }
        }
        self.hands = self
            .robots
            .iter()
            .map(|robot| deck.split_off(deck.len() - robot.hand_size()))
            .collect();
    }

    pub fn board(&self) -> &Board {
        &self.board
    }

    pub fn robots(&self) -> &[Robot] {
        &self.robots
    }

    pub fn hand(&self, robot: usize) -> &[Order] {
        &self.hands[robot]
    }

    /// Robot that acts first when speeds are equal.
    pub fn priority(&self) -> usize {
        self.priority
    }

    pub fn turn(&self) -> usize {
        self.turn
    }

    pub fn winner(&self) -> Option<usize> {
        self.winner
    }

    fn validate(&self, plans: &[Plan]) -> Result<(), ProgramError> {
        if self.winner.is_some() {
            return Err(ProgramError::GameOver);
        }
        if plans.len() != self.robots.len() {
            return Err(ProgramError::ProgramCount);
        }
        for (robot, plan) in plans.iter().enumerate() {
            let state = &self.robots[robot];
            if state.down {
                if plan.program != [None; STEPS] {
                    return Err(ProgramError::OutOfService { robot });
                }
                continue;
            }
            let mut hand = self.hands[robot].clone();
            for (step, order) in plan.program.into_iter().enumerate() {
                if state.locked[step].is_some() {
                    if order != state.locked[step] {
                        return Err(ProgramError::LockedStep { robot, step });
                    }
                    continue;
                }
                let Some(order) = order else {
                    return Err(ProgramError::EmptyStep { robot, step });
                };
                let Some(card) = hand.iter().position(|&c| c == order) else {
                    return Err(ProgramError::MissingCard { robot, order });
                };
                hand.swap_remove(card);
            }
        }
        Ok(())
    }

    /// Plays the five steps, prepares the next turn and returns what happened.
    /// On error, the game does not change.
    pub fn play_turn(&mut self, plans: &[Plan]) -> Result<Vec<GameEvent>, ProgramError> {
        self.validate(plans)?;
        let robots = std::mem::take(&mut self.robots);
        let mut simulation = Simulation::new(&self.board, robots);
        simulation.log = Some(Vec::new());
        for robot in 0..plans.len() {
            if simulation.robots[robot].down {
                simulation.robots[robot].damage = 0;
                simulation.record(|| GameEvent::ShutDown { robot });
            }
        }
        for step in 0..STEPS {
            simulation.record(|| GameEvent::Step(step));
            let orders: Vec<_> = plans.iter().map(|plan| plan.program[step]).collect();
            self.winner = simulation.play_step(&orders, self.priority);
            if self.winner.is_some() {
                break;
            }
        }
        if self.winner.is_none() {
            for (robot, plan) in simulation.robots.iter_mut().zip(plans) {
                // A robot that comes back is always in service.
                robot.down = plan.shut_down && robot.active;
            }
            simulation.respawn_robots();
        }
        let Simulation {
            mut robots, log, ..
        } = simulation;
        for (robot, plan) in robots.iter_mut().zip(plans) {
            robot.locked = std::array::from_fn(|step| {
                let locked = !robot.down && robot.is_step_locked(step);
                locked.then_some(plan.program[step]).flatten()
            });
        }
        self.robots = robots;
        if self.winner.is_none() {
            self.turn += 1;
            self.priority = (self.priority + 1) % self.robots.len();
            self.deal();
        }
        Ok(log.unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Direction::*;
    use Order::*;

    /// Plays one step with robots placed by hand.
    fn step(
        layout: &str,
        robots: &[(i32, i32, Direction)],
        orders: &[Option<Order>],
        priority: usize,
    ) -> (Vec<Robot>, Vec<GameEvent>, Option<usize>) {
        let board = Board::parse(layout).unwrap();
        let robots = robots
            .iter()
            .map(|&(x, y, d)| Robot::new(Cell::new(x, y), d))
            .collect();
        let mut simulation = Simulation::new(&board, robots);
        simulation.log = Some(Vec::new());
        let winner = simulation.play_step(orders, priority);
        (simulation.robots, simulation.log.unwrap(), winner)
    }

    fn cells(robots: &[Robot]) -> Vec<(i32, i32)> {
        robots.iter().map(|r| (r.cell.x, r.cell.y)).collect()
    }

    const CORRIDOR: &str = "A......1";

    #[test]
    fn each_order_has_its_effect() {
        let room = ".......\n.......\n.......\n...A...\n.......\n.......\n......1";
        for (order, cell, direction) in [
            (FullThrottle, (3, 0), North),
            (Cruise, (3, 1), North),
            (Nudge, (3, 2), North),
            (SlideLeft, (2, 3), North),
            (SlideRight, (4, 3), North),
            (PivotLeft, (3, 3), West),
            (PivotRight, (3, 3), East),
            (UTurn, (3, 3), South),
            (Retreat, (3, 4), North),
        ] {
            let (robots, _, _) = step(room, &[(3, 3, North)], &[Some(order)], 0);
            assert_eq!(cells(&robots), [cell], "{order:?}");
            assert_eq!(robots[0].direction, direction, "{order:?}");
        }
    }

    #[test]
    fn a_robot_pushes_the_whole_line() {
        let robots = [(0, 0, East), (1, 0, North), (2, 0, North)];
        let (robots, _, _) = step(CORRIDOR, &robots, &[Some(Nudge), None, None], 0);
        assert_eq!(cells(&robots), [(1, 0), (2, 0), (3, 0)]);
    }

    #[test]
    fn a_wall_blocks_the_whole_line() {
        let layout = "A......1\n........\nwall 2 0 E";
        let robots = [(0, 0, East), (1, 0, North), (2, 0, North)];
        let (robots, log, _) = step(layout, &robots, &[Some(FullThrottle), None, None], 0);
        assert_eq!(cells(&robots), [(0, 0), (1, 0), (2, 0)]);
        assert!(log.contains(&GameEvent::Blocked { robot: 0 }));
    }

    #[test]
    fn a_robot_pushed_into_a_pit_loses_its_order() {
        let layout = "A..#...1\n........";
        let robots = [(1, 0, East), (2, 0, South)];
        let orders = [Some(Nudge), Some(Retreat)];
        let (robots, log, _) = step(layout, &robots, &orders, 0);
        assert_eq!(robots[0].cell, Cell::new(2, 0));
        assert!(robots[0].active && !robots[1].active);
        assert!(!log.contains(&GameEvent::OrderPlayed {
            robot: 1,
            order: Retreat
        }));
    }

    #[test]
    fn leaving_the_board_is_a_fall() {
        let (robots, _, _) = step(CORRIDOR, &[(1, 0, West)], &[Some(FullThrottle)], 0);
        assert!(!robots[0].active);
    }

    fn play_order(log: &[GameEvent]) -> Vec<usize> {
        log.iter()
            .filter_map(|e| match e {
                GameEvent::OrderPlayed { robot, .. } => Some(*robot),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn fast_orders_go_first_and_retreat_goes_last() {
        let room = ".....\n.....\n.....\n.....\nABCD1";
        let robots = [(0, 3, North), (1, 3, North), (2, 3, North), (3, 3, North)];
        let orders = [Retreat, PivotRight, FullThrottle, Nudge].map(Some);
        let (_, log, _) = step(room, &robots, &orders, 0);
        assert_eq!(play_order(&log), [2, 3, 1, 0]);
    }

    #[test]
    fn priority_breaks_speed_ties() {
        let robots = [(0, 0, East), (2, 0, East), (4, 0, East)];
        let (_, log, _) = step(CORRIDOR, &robots, &[Some(PivotRight); 3], 1);
        assert_eq!(play_order(&log), [1, 2, 0]);
    }

    #[test]
    fn conveyors_move_a_line_together() {
        let (robots, _, _) = step("A>>...1", &[(1, 0, North), (2, 0, North)], &[None, None], 0);
        assert_eq!(cells(&robots), [(2, 0), (3, 0)]);
    }

    #[test]
    fn a_conveyor_conflict_stops_both_robots() {
        let robots = [(1, 0, North), (3, 0, North), (0, 0, North)];
        let (robots, _, _) = step(">>.<..A1", &robots, &[None; 3], 0);
        // The third robot follows the first one, so it stops too.
        assert_eq!(cells(&robots), [(1, 0), (3, 0), (0, 0)]);
    }

    #[test]
    fn facing_conveyors_do_not_swap_robots() {
        let (robots, _, _) = step(".><.A1", &[(1, 0, North), (2, 0, North)], &[None; 2], 0);
        assert_eq!(cells(&robots), [(1, 0), (2, 0)]);
    }

    #[test]
    fn a_laser_hits_only_the_first_robot() {
        let layout = "A......1\nlaser 0 0 E";
        let (robots, _, _) = step(layout, &[(4, 0, North), (2, 0, North)], &[None; 2], 0);
        assert_eq!((robots[0].damage, robots[1].damage), (0, 1));
    }

    #[test]
    fn a_wall_stops_a_laser() {
        let layout = "A......1\n........\nlaser 0 0 E\nwall 3 0 E";
        let (robots, _, _) = step(layout, &[(4, 0, North)], &[None], 0);
        assert_eq!(robots[0].damage, 0);
    }

    #[test]
    fn a_workshop_repairs_one_point() {
        let board = Board::parse("A+1").unwrap();
        let mut robot = Robot::new(Cell::new(1, 0), North);
        robot.damage = 2;
        let mut simulation = Simulation::new(&board, vec![robot]);
        simulation.play_step(&[None], 0);
        assert_eq!(simulation.robots[0].damage, 1);
    }

    #[test]
    fn beacons_are_validated_in_order() {
        let (robots, _, winner) = step("A.21", &[(2, 0, East)], &[None], 0);
        assert_eq!((robots[0].beacons, winner), (0, None));
        let (robots, _, winner) = step("A.21", &[(2, 0, East)], &[Some(Nudge)], 0);
        assert_eq!((robots[0].beacons, winner), (1, None));
        assert_eq!(robots[0].respawn, Cell::new(3, 0));
        let (_, _, winner) = step("A.1", &[(1, 0, East)], &[Some(Nudge)], 0);
        assert_eq!(winner, Some(0));
    }

    fn game(layout: &str, hand: [Order; HAND_SIZE]) -> Game {
        let mut game = Game::new(Board::parse(layout).unwrap(), 1, 7);
        game.hands[0] = hand.to_vec();
        game
    }

    #[test]
    fn robots_fire_ahead_and_hit_only_the_first_robot() {
        let robots = [(0, 0, East), (3, 0, West), (5, 0, North)];
        let (robots, log, _) = step(CORRIDOR, &robots, &[None; 3], 0);
        let damage: Vec<u8> = robots.iter().map(|r| r.damage).collect();
        assert_eq!(damage, [1, 1, 0]);
        let shots = log.iter().find_map(|event| match event {
            GameEvent::Lasers(shots) => Some(shots.clone()),
            _ => None,
        });
        assert_eq!(
            shots.unwrap()[0],
            Shot {
                shooter: Some(0),
                start: Cell::new(0, 0),
                end: Cell::new(3, 0),
                target: Some(1),
            }
        );
    }

    #[test]
    fn a_wall_stops_the_shot_of_a_robot() {
        let layout = "A......1\n........\nwall 1 0 E";
        let robots = [(0, 0, East), (3, 0, North)];
        let (robots, _, _) = step(layout, &robots, &[None; 2], 0);
        assert_eq!(robots[1].damage, 0);
    }

    #[test]
    fn the_tenth_damage_point_destroys_the_robot() {
        let mut game = game("A...1\nlaser 0 0 E", [PivotRight; HAND_SIZE]);
        game.robots[0].damage = 8;
        game.hands[0].truncate(1);
        game.robots[0].locked[1..].fill(Some(PivotRight));
        let log = game.play_turn(&[[Some(PivotRight); STEPS].into()]).unwrap();
        let damaged = GameEvent::Damage {
            robot: 0,
            damage: 9,
        };
        assert!(log.contains(&damaged));
        assert!(log.contains(&GameEvent::Destroyed { robot: 0 }));
        let robot = &game.robots[0];
        assert!(robot.active);
        assert_eq!(robot.damage, RESPAWN_DAMAGE);
        assert_eq!(robot.locked, [None; STEPS]);
        assert_eq!(game.hand(0).len(), 7);
    }

    #[test]
    fn damage_reduces_the_hand_and_locks_the_last_steps() {
        let mut game = game("A...1", [PivotRight; HAND_SIZE]);
        for (damage, cards, locked) in [(0, 9, 0), (4, 5, 0), (5, 4, 1), (7, 2, 3), (9, 0, 5)] {
            game.robots[0] = Robot::new(Cell::new(0, 0), North);
            game.robots[0].damage = damage;
            game.hands[0] = vec![PivotRight; HAND_SIZE];
            game.play_turn(&[[Some(PivotRight); STEPS].into()]).unwrap();
            assert_eq!(game.hand(0).len(), cards, "{damage}");
            let expected: Program =
                std::array::from_fn(|step| (step >= STEPS - locked).then_some(PivotRight));
            assert_eq!(game.robots[0].locked, expected, "{damage}");
        }
    }

    #[test]
    fn a_locked_order_cannot_change() {
        let mut game = game("A...1", [PivotRight; HAND_SIZE]);
        game.robots[0].damage = 5;
        game.robots[0].locked[4] = Some(UTurn);
        assert_eq!(
            game.play_turn(&[[Some(PivotRight); STEPS].into()]),
            Err(ProgramError::LockedStep { robot: 0, step: 4 })
        );
        let mut program = [Some(PivotRight); STEPS];
        program[4] = Some(UTurn);
        assert!(game.play_turn(&[program.into()]).is_ok());
    }

    #[test]
    fn a_shutdown_repairs_everything_and_skips_one_turn() {
        let mut game = game("A...1", [PivotRight; HAND_SIZE]);
        game.robots[0].damage = 4;
        let plan = Plan {
            program: [Some(PivotRight); STEPS],
            shut_down: true,
        };
        game.play_turn(&[plan]).unwrap();
        assert!(game.robots[0].down);
        assert_eq!(
            game.robots[0].damage, 4,
            "the repair is during the next turn"
        );
        assert!(game.hand(0).is_empty());

        assert_eq!(
            game.play_turn(&[plan]),
            Err(ProgramError::OutOfService { robot: 0 })
        );
        let log = game.play_turn(&[Plan::default()]).unwrap();
        assert_eq!(log[0], GameEvent::ShutDown { robot: 0 });
        assert!(play_order(&log).is_empty());
        assert!(!game.robots[0].down);
        assert_eq!(game.robots[0].damage, 0);
        assert_eq!(game.hand(0).len(), HAND_SIZE);
    }

    #[test]
    fn a_robot_out_of_service_does_not_fire_but_takes_damage() {
        let board = Board::parse(CORRIDOR).unwrap();
        let mut down = Robot::new(Cell::new(0, 0), East);
        down.down = true;
        let other = Robot::new(Cell::new(3, 0), West);
        let mut simulation = Simulation::new(&board, vec![down, other]);
        simulation.play_step(&[None; 2], 0);
        assert_eq!(simulation.robots[0].damage, 1);
        assert_eq!(simulation.robots[1].damage, 0);
    }

    #[test]
    fn damage_while_out_of_service_locks_random_orders() {
        let mut game = game("A...1\nlaser 0 0 E", [PivotRight; HAND_SIZE]);
        game.robots[0].down = true;
        game.play_turn(&[Plan::default()]).unwrap();
        assert_eq!(game.robots[0].damage, 5);
        assert!(game.robots[0].locked[4].is_some());
        assert_eq!(game.robots[0].locked[..4], [None; 4]);
    }

    #[test]
    fn a_fallen_robot_comes_back_at_the_end_of_the_turn() {
        let mut game = game(".A...1", [Nudge; HAND_SIZE]);
        let log = game.play_turn(&[[Some(Nudge); STEPS].into()]).unwrap();
        let robot = &game.robots[0];
        assert!(robot.active);
        assert_eq!(
            (robot.cell, robot.damage),
            (Cell::new(1, 0), RESPAWN_DAMAGE)
        );
        assert_eq!(play_order(&log), [0], "the rest of the program is lost");
    }

    #[test]
    fn an_occupied_respawn_uses_a_nearby_cell() {
        let board = Board::parse(".A...1").unwrap();
        let mut absent = Robot::new(Cell::new(1, 0), North);
        absent.active = false;
        let present = Robot::new(Cell::new(1, 0), North);
        let mut simulation = Simulation::new(&board, vec![absent, present]);
        simulation.respawn_robots();
        assert_eq!(cells(&simulation.robots), [(0, 0), (1, 0)]);
    }

    #[test]
    fn an_invalid_program_does_not_change_the_game() {
        let mut game = game(CORRIDOR, [PivotRight; HAND_SIZE]);
        let before = game.robots.clone();
        assert!(game.play_turn(&[[None; STEPS].into()]).is_err());
        assert!(game.play_turn(&[[Some(Retreat); STEPS].into()]).is_err());
        assert!(game.play_turn(&[]).is_err());
        assert_eq!((game.robots.clone(), game.turn), (before, 1));
    }
}
