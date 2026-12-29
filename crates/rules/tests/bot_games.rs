//! Full games between bots, on the real board.

use rules::{Board, Game, GameEvent, Program, bot};

const BOARD: &str = include_str!("../../../assets/boards/north_workshop.txt");
const MAX_TURNS: usize = 60;

fn play(seed: u64) -> (Game, Vec<GameEvent>) {
    let mut game = Game::new(Board::parse(BOARD).unwrap(), 4, seed);
    let mut log = Vec::new();
    while game.winner().is_none() && game.turn() <= MAX_TURNS {
        let programs: Vec<Program> = (0..4).map(|r| bot::choose(&game, r)).collect();
        log.extend(game.play_turn(&programs).unwrap());
        for (i, robot) in game.robots().iter().enumerate() {
            if game.winner().is_none() {
                assert!(robot.active && !game.board().is_deadly(robot.cell));
            }
            for other in &game.robots()[..i] {
                assert!(!robot.active || !other.active || robot.cell != other.cell);
            }
        }
    }
    (game, log)
}

#[test]
fn the_same_seed_gives_the_same_game() {
    assert_eq!(play(42).1, play(42).1);
    assert_ne!(play(42).1, play(43).1);
}

#[test]
fn a_hundred_bot_games_finish() {
    let threads: Vec<_> = (0..4)
        .map(|f| std::thread::spawn(move || (f * 25..(f + 1) * 25).map(play).collect::<Vec<_>>()))
        .collect();
    let games: Vec<_> = threads
        .into_iter()
        .flat_map(|f| f.join().unwrap())
        .collect();

    let mut wins = [0; 4];
    let (mut turns, mut falls, mut broken) = (0, 0, 0);
    for (game, log) in &games {
        if let Some(winner) = game.winner() {
            wins[winner] += 1;
        }
        turns += game.turn();
        falls += log
            .iter()
            .filter(|e| matches!(e, GameEvent::Fall { .. }))
            .count();
        broken += log
            .iter()
            .filter(|e| matches!(e, GameEvent::Breakdown { .. }))
            .count();
    }
    println!("wins {wins:?}, turns {turns}, falls {falls}, breakdowns {broken}");
    assert!(wins.iter().sum::<usize>() >= 95, "{wins:?}");
}
