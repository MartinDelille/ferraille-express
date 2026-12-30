//! Where the board and the panels go, for the current size of the window.

use bevy::prelude::*;

use crate::session::Session;

/// Side panel and bottom panel of a large window.
const SIDE_WIDTH: f32 = 320.0;
const BOTTOM_HEIGHT: f32 = 236.0;
/// Below this size, nine cards in a row do not fit.
const WIDE_MIN: Vec2 = Vec2::new(1220.0, 640.0);

pub const TOOLBAR_HEIGHT: f32 = 48.0;
const STATUS_HEIGHT: f32 = 58.0;
/// Space around and between the tiles of a compact layout.
pub const GAP: f32 = 6.0;
const COLUMNS: f32 = 5.0;
/// One row of steps and two rows of cards.
const ROWS: f32 = 3.0;
const TILE_MAX: Vec2 = Vec2::new(92.0, 82.0);
const TILE_MIN_HEIGHT: f32 = 50.0;

#[derive(Resource, Clone, Copy, PartialEq, Debug)]
pub struct Layout {
    /// Phone or tablet: small tiles, short texts and no full log.
    pub compact: bool,
    pub board: Rect,
    /// State of the race.
    pub status: Rect,
    /// Cards and program.
    pub controls: Rect,
    /// Camera and speed buttons.
    pub toolbar: Rect,
    pub tile: Vec2,
    /// Size of a board cell on the screen in the board view, in pixels.
    pub cell: f32,
}

impl Layout {
    pub fn new(window: Vec2, board_size: Vec2) -> Self {
        // A window can be tiny for a moment, for example when it opens.
        let window = window.max(Vec2::splat(200.0));
        let mut layout = if window.cmpge(WIDE_MIN).all() {
            Self::wide(window)
        } else if window.x < window.y {
            Self::portrait(window)
        } else {
            Self::landscape(window)
        };
        // Margin of half a cell around the board.
        layout.cell = (layout.board.size() / (board_size + 1.0)).min_element();
        layout
    }

    fn wide(window: Vec2) -> Self {
        let split = window - Vec2::new(SIDE_WIDTH, BOTTOM_HEIGHT);
        let toolbar_top = window.y - TOOLBAR_HEIGHT;
        Self {
            compact: false,
            board: Rect::from_corners(Vec2::ZERO, split),
            status: Rect::new(split.x, 0.0, window.x, toolbar_top),
            controls: Rect::new(0.0, split.y, split.x, window.y),
            toolbar: Rect::new(split.x, toolbar_top, window.x, window.y),
            tile: TILE_MAX,
            cell: 0.0,
        }
    }

    /// Status, board, cards and buttons from top to bottom.
    fn portrait(window: Vec2) -> Self {
        let free = window.y - STATUS_HEIGHT - TOOLBAR_HEIGHT;
        // The board is a square: it gets the full width when possible.
        let tile = tile(window.x, free - window.x);
        let toolbar_top = window.y - TOOLBAR_HEIGHT;
        let controls_top = toolbar_top - controls_height(tile);
        Self {
            compact: true,
            status: Rect::new(0.0, 0.0, window.x, STATUS_HEIGHT),
            board: Rect::new(
                0.0,
                STATUS_HEIGHT,
                window.x,
                controls_top.max(STATUS_HEIGHT + 50.0),
            ),
            controls: Rect::new(0.0, controls_top, window.x, toolbar_top),
            toolbar: Rect::new(0.0, toolbar_top, window.x, window.y),
            tile,
            cell: 0.0,
        }
    }

    /// Board on the left, everything else on the right.
    fn landscape(window: Vec2) -> Self {
        let side = (window.x * 0.46).clamp(280.0, 500.0).min(window.x - 50.0);
        let left = window.x - side;
        let toolbar_top = window.y - TOOLBAR_HEIGHT;
        Self {
            compact: true,
            board: Rect::new(0.0, 0.0, left, window.y),
            status: Rect::new(left, 0.0, window.x, STATUS_HEIGHT),
            controls: Rect::new(left, STATUS_HEIGHT, window.x, toolbar_top),
            toolbar: Rect::new(left, toolbar_top, window.x, window.y),
            tile: tile(side, toolbar_top - STATUS_HEIGHT),
            cell: 0.0,
        }
    }
}

/// Largest tile that fits in the area of the controls.
fn tile(width: f32, height: f32) -> Vec2 {
    let size = Vec2::new(
        (width - GAP * (COLUMNS + 1.0)) / COLUMNS,
        (height - GAP * (ROWS + 1.0)) / ROWS,
    );
    let size = size.min(TILE_MAX).floor();
    Vec2::new(size.x, size.y.max(TILE_MIN_HEIGHT))
}

fn controls_height(tile: Vec2) -> f32 {
    tile.y * ROWS + GAP * (ROWS + 1.0)
}

pub struct LayoutPlugin;

impl Plugin for LayoutPlugin {
    fn build(&self, app: &mut App) {
        let size = board_size(app.world().resource::<Session>());
        app.insert_resource(Layout::new(WIDE_MIN, size))
            .add_systems(PreUpdate, update_layout);
    }
}

fn board_size(session: &Session) -> Vec2 {
    let board = session.game.board();
    Vec2::new(board.width() as f32, board.height() as f32)
}

fn update_layout(window: Single<&Window>, session: Res<Session>, mut layout: ResMut<Layout>) {
    layout.set_if_neq(Layout::new(window.size(), board_size(&session)));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Common screens: phones in both directions, tablets and computers.
    const SCREENS: [(f32, f32); 9] = [
        (360.0, 640.0),
        (390.0, 664.0),
        (430.0, 932.0),
        (667.0, 331.0),
        (844.0, 390.0),
        (768.0, 1024.0),
        (1024.0, 768.0),
        (1280.0, 860.0),
        (1920.0, 1080.0),
    ];

    fn layouts() -> impl Iterator<Item = (Vec2, Layout)> {
        SCREENS.into_iter().map(|(width, height)| {
            let window = Vec2::new(width, height);
            (window, Layout::new(window, Vec2::splat(12.0)))
        })
    }

    #[test]
    fn areas_stay_in_the_window_and_do_not_overlap() {
        for (window, layout) in layouts() {
            let areas = [layout.board, layout.status, layout.controls, layout.toolbar];
            for (index, area) in areas.iter().enumerate() {
                assert!(area.min.cmpge(Vec2::ZERO).all(), "{window}: {area:?}");
                assert!(area.max.cmple(window).all(), "{window}: {area:?}");
                assert!(!area.is_empty(), "{window}: {area:?}");
                for other in &areas[index + 1..] {
                    assert!(area.intersect(*other).is_empty(), "{window}: {area:?}");
                }
            }
        }
    }

    #[test]
    fn compact_tiles_fit_and_are_large_enough_for_a_finger() {
        for (window, layout) in layouts().filter(|(_, layout)| layout.compact) {
            let tile = layout.tile;
            assert!(tile.x >= 44.0 && tile.y >= 44.0, "{window}: {tile}");
            let width = tile.x * COLUMNS + GAP * (COLUMNS + 1.0);
            assert!(width <= layout.controls.width() + 0.01, "{window}");
            assert!(
                controls_height(tile) <= layout.controls.height() + 0.01,
                "{window}"
            );
        }
    }

    #[test]
    fn board_cells_stay_readable() {
        for (window, layout) in layouts() {
            assert!(layout.cell >= 22.0, "{window}: {}", layout.cell);
        }
    }
}
