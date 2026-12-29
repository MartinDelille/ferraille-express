//! The state of a game and the sequence of a turn.

use std::fmt;

use crate::board::{Board, Cell, Direction, Terrain};
use crate::cards::{Order, deal, deck};
use crate::rng::Rng;
use crate::{BREAKDOWN_THRESHOLD, HAND_SIZE, STEPS};

/// One order per step. A broken step stays empty.
pub type Program = [Option<Order>; STEPS];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Robot {
    pub cell: Cell,
    pub direction: Direction,
    /// Number of validated beacons. It is also the index of the next one.
    pub beacons: usize,
    pub damage: u8,
    /// Broken steps for the turn to program.
    pub broken: [bool; STEPS],
    /// Cell where the robot comes back after a fall.
    pub respawn: Cell,
    /// False between a fall and the end of the turn.
    pub active: bool,
}

impl Robot {
    pub fn new(cell: Cell, direction: Direction) -> Self {
        Self {
            cell,
            direction,
            beacons: 0,
            damage: 0,
            broken: [false; STEPS],
            respawn: cell,
            active: true,
        }
    }
}

/// What happens during a turn, in order. Robots are indices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GameEvent {
    Step(usize),
    OrderPlayed {
        robot: usize,
        order: Order,
    },
    BrokenStep {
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
    /// First and last cell of each beam.
    Lasers(Vec<(Cell, Cell)>),
    Damage {
        robot: usize,
        damage: u8,
    },
    /// This step will be skipped next turn.
    Breakdown {
        robot: usize,
        step: usize,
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
    BrokenStep { robot: usize, step: usize },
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
            Self::BrokenStep { robot, step } => {
                write!(f, "robot {robot}: step {} is broken", step + 1)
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
    pub next_broken: Vec<[bool; STEPS]>,
    pub rng: Rng,
    pub log: Option<Vec<GameEvent>>,
}

impl<'a> Simulation<'a> {
    pub fn new(board: &'a Board, robots: Vec<Robot>, rng: Rng) -> Self {
        Self {
            board,
            next_broken: vec![[false; STEPS]; robots.len()],
            robots,
            rng,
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
            if !self.robots[robot].active {
                continue;
            }
            match orders[robot] {
                Some(order) => queue.push((robot, order)),
                None => self.record(|| GameEvent::BrokenStep { robot }),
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
                self.damage_robot(robot);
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

    fn fire_lasers(&mut self) {
        let mut beams = Vec::new();
        let mut hits = Vec::new();
        for &laser in self.board.lasers() {
            let mut end = laser.origin;
            for cell in self.board.laser_path(laser) {
                end = cell;
                if let Some(robot) = self.occupant(cell) {
                    hits.push(robot);
                    break;
                }
            }
            beams.push((laser.origin, end));
        }
        // A shot without a target changes nothing, so do not animate it.
        if hits.is_empty() {
            return;
        }
        self.record(|| GameEvent::Lasers(beams));
        for robot in hits {
            self.damage_robot(robot);
        }
    }

    fn damage_robot(&mut self, robot: usize) {
        self.robots[robot].damage += 1;
        let damage = self.robots[robot].damage;
        self.record(|| GameEvent::Damage { robot, damage });
        if damage < BREAKDOWN_THRESHOLD {
            return;
        }
        self.robots[robot].damage -= BREAKDOWN_THRESHOLD;
        let healthy: Vec<usize> = (0..STEPS)
            .filter(|&e| !self.next_broken[robot][e])
            .collect();
        if !healthy.is_empty() {
            let step = healthy[self.rng.below(healthy.len())];
            self.next_broken[robot][step] = true;
            self.record(|| GameEvent::Breakdown { robot, step });
        }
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
            self.record(|| GameEvent::Respawn { robot, cell });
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
        Self {
            board,
            robots,
            hands: deal(count, &mut rng),
            rng,
            priority: 0,
            turn: 1,
            winner: None,
        }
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

    fn validate(&self, programs: &[Program]) -> Result<(), ProgramError> {
        if self.winner.is_some() {
            return Err(ProgramError::GameOver);
        }
        if programs.len() != self.robots.len() {
            return Err(ProgramError::ProgramCount);
        }
        for (robot, program) in programs.iter().enumerate() {
            let mut hand = self.hands[robot].clone();
            for (step, order) in program.iter().enumerate() {
                match (order, self.robots[robot].broken[step]) {
                    (None, true) => {}
                    (None, false) => return Err(ProgramError::EmptyStep { robot, step }),
                    (Some(_), true) => return Err(ProgramError::BrokenStep { robot, step }),
                    (&Some(order), false) => match hand.iter().position(|&c| c == order) {
                        Some(card) => {
                            hand.swap_remove(card);
                        }
                        None => return Err(ProgramError::MissingCard { robot, order }),
                    },
                }
            }
        }
        Ok(())
    }

    /// Plays the five steps, prepares the next turn and returns what happened.
    /// On error, the game does not change.
    pub fn play_turn(&mut self, programs: &[Program]) -> Result<Vec<GameEvent>, ProgramError> {
        self.validate(programs)?;
        let robots = std::mem::take(&mut self.robots);
        let mut simulation = Simulation::new(&self.board, robots, self.rng.clone());
        simulation.log = Some(Vec::new());
        for step in 0..STEPS {
            simulation.record(|| GameEvent::Step(step));
            let orders: Vec<_> = programs.iter().map(|p| p[step]).collect();
            self.winner = simulation.play_step(&orders, self.priority);
            if self.winner.is_some() {
                break;
            }
        }
        if self.winner.is_none() {
            simulation.respawn_robots();
        }
        let Simulation {
            mut robots,
            next_broken,
            rng,
            log,
            ..
        } = simulation;
        for (robot, broken) in robots.iter_mut().zip(next_broken) {
            robot.broken = broken;
        }
        self.robots = robots;
        self.rng = rng;
        if self.winner.is_none() {
            self.turn += 1;
            self.priority = (self.priority + 1) % self.robots.len();
            self.hands = deal(self.robots.len(), &mut self.rng);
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
        let mut simulation = Simulation::new(&board, robots, Rng::new(1));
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
        assert_eq!(robots[1].damage, 1);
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
        let mut simulation = Simulation::new(&board, vec![robot], Rng::new(1));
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
    fn three_damage_break_a_step_for_one_turn_only() {
        // The robot stays under the laser: five damage, so one breakdown and 2 left.
        let mut game = game("A...1\nlaser 0 0 E", [PivotRight; HAND_SIZE]);
        let log = game.play_turn(&[[Some(PivotRight); STEPS]]).unwrap();
        let step = log
            .iter()
            .find_map(|e| match e {
                GameEvent::Breakdown { step, .. } => Some(*step),
                _ => None,
            })
            .unwrap();
        assert!(game.robots[0].broken[step]);
        assert_eq!(game.robots[0].damage, 2);

        game.robots[0].damage = 0;
        game.board = Board::parse("A...1").unwrap();
        game.hands[0] = vec![PivotRight; HAND_SIZE];
        let mut program = [Some(PivotRight); STEPS];
        assert_eq!(
            game.play_turn(&[program]),
            Err(ProgramError::BrokenStep { robot: 0, step })
        );
        program[step] = None;
        let log = game.play_turn(&[program]).unwrap();
        assert!(log.contains(&GameEvent::BrokenStep { robot: 0 }));
        assert_eq!(game.robots[0].broken, [false; STEPS]);
    }

    #[test]
    fn a_fallen_robot_comes_back_at_the_end_of_the_turn() {
        let mut game = game(".A...1", [Nudge; HAND_SIZE]);
        let log = game.play_turn(&[[Some(Nudge); STEPS]]).unwrap();
        let robot = &game.robots[0];
        assert!(robot.active);
        assert_eq!((robot.cell, robot.damage), (Cell::new(1, 0), 1));
        assert_eq!(play_order(&log), [0], "the rest of the program is lost");
    }

    #[test]
    fn an_occupied_respawn_uses_a_nearby_cell() {
        let board = Board::parse(".A...1").unwrap();
        let mut absent = Robot::new(Cell::new(1, 0), North);
        absent.active = false;
        let present = Robot::new(Cell::new(1, 0), North);
        let mut simulation = Simulation::new(&board, vec![absent, present], Rng::new(1));
        simulation.respawn_robots();
        assert_eq!(cells(&simulation.robots), [(0, 0), (1, 0)]);
    }

    #[test]
    fn an_invalid_program_does_not_change_the_game() {
        let mut game = game(CORRIDOR, [PivotRight; HAND_SIZE]);
        let before = game.robots.clone();
        assert!(game.play_turn(&[[None; STEPS]]).is_err());
        assert!(game.play_turn(&[[Some(Retreat); STEPS]]).is_err());
        assert!(game.play_turn(&[]).is_err());
        assert_eq!((game.robots.clone(), game.turn), (before, 1));
    }
}
