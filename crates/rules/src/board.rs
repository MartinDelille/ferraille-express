//! The board: terrain, walls, lasers and parsing from a text file.

use std::collections::VecDeque;
use std::fmt;

/// Position in columns (`x`, to the east) and rows (`y`, to the south).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Cell {
    pub x: i32,
    pub y: i32,
}

impl Cell {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }

    pub fn neighbor(self, direction: Direction) -> Self {
        let (dx, dy) = direction.offset();
        Self::new(self.x + dx, self.y + dy)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Direction {
    North,
    East,
    South,
    West,
}

impl Direction {
    pub const ALL: [Direction; 4] = [
        Direction::North,
        Direction::East,
        Direction::South,
        Direction::West,
    ];

    pub fn offset(self) -> (i32, i32) {
        match self {
            Direction::North => (0, -1),
            Direction::East => (1, 0),
            Direction::South => (0, 1),
            Direction::West => (-1, 0),
        }
    }

    /// Turns to the right by a number of quarter turns.
    pub fn turned(self, quarters: usize) -> Self {
        Self::ALL[(self as usize + quarters) % 4]
    }

    pub fn right(self) -> Self {
        self.turned(1)
    }

    pub fn opposite(self) -> Self {
        self.turned(2)
    }

    pub fn left(self) -> Self {
        self.turned(3)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Terrain {
    Floor,
    Pit,
    Conveyor(Direction),
    Workshop,
    /// Beacon number, starting at 0.
    Beacon(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Laser {
    pub origin: Cell,
    pub direction: Direction,
}

/// Board parsing error, with a message for the author of the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoardError(pub String);

impl fmt::Display for BoardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid board: {}", self.0)
    }
}

impl std::error::Error for BoardError {}

/// Distance of a cell that cannot reach the beacon.
pub const UNREACHABLE: u32 = u32::MAX;

#[derive(Clone, Debug)]
pub struct Board {
    width: i32,
    height: i32,
    terrain: Vec<Terrain>,
    walls: Vec<[bool; 4]>,
    lasers: Vec<Laser>,
    beacons: Vec<Cell>,
    starts: Vec<Cell>,
    /// For each beacon, number of moves from each cell.
    distances: Vec<Vec<u32>>,
}

impl Board {
    /// Parses a board. `assets/boards/north_workshop.txt` describes the format.
    pub fn parse(text: &str) -> Result<Self, BoardError> {
        let error = |message: String| Err(BoardError(message));
        let mut rows = Vec::new();
        let mut directives = Vec::new();
        for line in text.lines().map(str::trim) {
            if line.is_empty() || line.starts_with(';') {
                continue;
            }
            if line.starts_with("wall ") || line.starts_with("laser ") {
                directives.push(line);
            } else {
                rows.push(line);
            }
        }

        let height = rows.len() as i32;
        let width = rows.first().map_or(0, |l| l.chars().count()) as i32;
        if width == 0 {
            return error("no cells".into());
        }

        let mut terrain = Vec::new();
        let mut beacons: Vec<(usize, Cell)> = Vec::new();
        let mut starts: Vec<(char, Cell)> = Vec::new();
        for (y, line) in rows.iter().enumerate() {
            if line.chars().count() as i32 != width {
                return error(format!("row {y} does not have {width} cells"));
            }
            for (x, symbol) in line.chars().enumerate() {
                let cell = Cell::new(x as i32, y as i32);
                terrain.push(match symbol {
                    '.' => Terrain::Floor,
                    '#' => Terrain::Pit,
                    '+' => Terrain::Workshop,
                    '^' => Terrain::Conveyor(Direction::North),
                    '>' => Terrain::Conveyor(Direction::East),
                    'v' => Terrain::Conveyor(Direction::South),
                    '<' => Terrain::Conveyor(Direction::West),
                    '1'..='9' => {
                        let numero = symbol as usize - '1' as usize;
                        beacons.push((numero, cell));
                        Terrain::Beacon(numero)
                    }
                    'A'..='H' => {
                        starts.push((symbol, cell));
                        Terrain::Floor
                    }
                    _ => return error(format!("unknown symbol \"{symbol}\"")),
                });
            }
        }

        beacons.sort_by_key(|b| b.0);
        if beacons.is_empty() || beacons.iter().enumerate().any(|(i, b)| i != b.0) {
            return error("beacons must be 1, 2, 3… without gaps or duplicates".into());
        }
        starts.sort_by_key(|d| d.0);
        if starts.is_empty() || starts.windows(2).any(|d| d[0].0 == d[1].0) {
            return error("at least one start is required, without duplicates".into());
        }

        let mut board = Self {
            width,
            height,
            walls: vec![[false; 4]; terrain.len()],
            terrain,
            lasers: Vec::new(),
            beacons: beacons.into_iter().map(|b| b.1).collect(),
            starts: starts.into_iter().map(|d| d.1).collect(),
            distances: Vec::new(),
        };
        for directive in directives {
            board.parse_directive(directive)?;
        }
        board.distances = board
            .beacons
            .iter()
            .map(|&beacon| board.distances_to(beacon))
            .collect();
        for &start in &board.starts {
            for (numero, distances) in board.distances.iter().enumerate() {
                if distances[board.index(start)] == UNREACHABLE {
                    return error(format!("beacon {} is unreachable", numero + 1));
                }
            }
        }
        Ok(board)
    }

    fn parse_directive(&mut self, directive: &str) -> Result<(), BoardError> {
        let error = || BoardError(format!("invalid directive \"{directive}\""));
        let words: Vec<&str> = directive.split_whitespace().collect();
        let [kind, x, y, direction] = words[..] else {
            return Err(error());
        };
        let cell = Cell::new(
            x.parse().map_err(|_| error())?,
            y.parse().map_err(|_| error())?,
        );
        let direction = match direction {
            "N" => Direction::North,
            "E" => Direction::East,
            "S" => Direction::South,
            "W" => Direction::West,
            _ => return Err(error()),
        };
        if !self.contains(cell) {
            return Err(error());
        }
        if kind == "wall" {
            let index = self.index(cell);
            self.walls[index][direction as usize] = true;
            let neighbor = cell.neighbor(direction);
            if self.contains(neighbor) {
                let index = self.index(neighbor);
                self.walls[index][direction.opposite() as usize] = true;
            }
        } else {
            self.lasers.push(Laser {
                origin: cell,
                direction,
            });
        }
        Ok(())
    }

    fn distances_to(&self, beacon: Cell) -> Vec<u32> {
        let mut distances = vec![UNREACHABLE; self.terrain.len()];
        distances[self.index(beacon)] = 0;
        let mut queue = VecDeque::from([beacon]);
        while let Some(cell) = queue.pop_front() {
            let next_distance = distances[self.index(cell)] + 1;
            for direction in Direction::ALL {
                let neighbor = cell.neighbor(direction);
                if self.is_deadly(neighbor) || self.has_wall(cell, direction) {
                    continue;
                }
                let index = self.index(neighbor);
                if distances[index] == UNREACHABLE {
                    distances[index] = next_distance;
                    queue.push_back(neighbor);
                }
            }
        }
        distances
    }

    fn index(&self, cell: Cell) -> usize {
        (cell.y * self.width + cell.x) as usize
    }

    pub fn width(&self) -> i32 {
        self.width
    }

    pub fn height(&self) -> i32 {
        self.height
    }

    pub fn contains(&self, cell: Cell) -> bool {
        (0..self.width).contains(&cell.x) && (0..self.height).contains(&cell.y)
    }

    /// Terrain of the cell, or `None` outside the board.
    pub fn terrain(&self, cell: Cell) -> Option<Terrain> {
        self.contains(cell).then(|| self.terrain[self.index(cell)])
    }

    /// True if a robot falls in this cell: a pit or the outside of the board.
    pub fn is_deadly(&self, cell: Cell) -> bool {
        matches!(self.terrain(cell), None | Some(Terrain::Pit))
    }

    pub fn has_wall(&self, cell: Cell, direction: Direction) -> bool {
        self.contains(cell) && self.walls[self.index(cell)][direction as usize]
    }

    pub fn cells(&self) -> impl Iterator<Item = Cell> + '_ {
        (0..self.height).flat_map(|y| (0..self.width).map(move |x| Cell::new(x, y)))
    }

    pub fn lasers(&self) -> &[Laser] {
        &self.lasers
    }

    pub fn beacons(&self) -> &[Cell] {
        &self.beacons
    }

    pub fn starts(&self) -> &[Cell] {
        &self.starts
    }

    /// Number of moves to a beacon, without counting rotations.
    pub fn distance(&self, cell: Cell, beacon: usize) -> u32 {
        if self.contains(cell) {
            self.distances[beacon][self.index(cell)]
        } else {
            UNREACHABLE
        }
    }

    /// Cells crossed by a laser up to the first wall, ignoring robots.
    pub fn laser_path(&self, laser: Laser) -> impl Iterator<Item = Cell> + '_ {
        let mut next = Some(laser.origin);
        std::iter::from_fn(move || {
            let cell = next?;
            let neighbor = cell.neighbor(laser.direction);
            next = (self.contains(neighbor) && !self.has_wall(cell, laser.direction))
                .then_some(neighbor);
            Some(cell)
        })
    }
}
