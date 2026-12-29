//! The orders, their speed and the shared deck.

use crate::HAND_SIZE;
use crate::rng::Rng;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Order {
    FullThrottle,
    Cruise,
    Nudge,
    SlideLeft,
    SlideRight,
    PivotLeft,
    PivotRight,
    UTurn,
    Retreat,
}

/// Deck contents: each order and its number of copies.
pub const COMPOSITION: [(Order, usize); 9] = [
    (Order::FullThrottle, 5),
    (Order::Cruise, 8),
    (Order::Nudge, 10),
    (Order::SlideLeft, 3),
    (Order::SlideRight, 3),
    (Order::PivotLeft, 12),
    (Order::PivotRight, 12),
    (Order::UTurn, 3),
    (Order::Retreat, 4),
];

impl Order {
    /// The fastest order acts first.
    pub fn speed(self) -> u8 {
        match self {
            Order::FullThrottle => 7,
            Order::Cruise => 6,
            Order::Nudge => 5,
            Order::SlideLeft | Order::SlideRight => 4,
            Order::PivotLeft | Order::PivotRight => 3,
            Order::UTurn => 2,
            Order::Retreat => 1,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Order::FullThrottle => "Plein gaz",
            Order::Cruise => "Cadence",
            Order::Nudge => "Petit pas",
            Order::SlideLeft => "Dérapage gauche",
            Order::SlideRight => "Dérapage droit",
            Order::PivotLeft => "Pivot gauche",
            Order::PivotRight => "Pivot droit",
            Order::UTurn => "Volte-face",
            Order::Retreat => "Repli",
        }
    }
}

pub fn deck() -> Vec<Order> {
    COMPOSITION
        .iter()
        .flat_map(|&(order, count)| std::iter::repeat_n(order, count))
        .collect()
}

/// Shuffles a full deck and gives a hand to each robot.
pub fn deal(robots: usize, rng: &mut Rng) -> Vec<Vec<Order>> {
    let mut deck = deck();
    rng.shuffle(&mut deck);
    deck.chunks(HAND_SIZE)
        .take(robots)
        .map(<[Order]>::to_vec)
        .collect()
}
