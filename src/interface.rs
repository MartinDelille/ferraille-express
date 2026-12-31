//! Panels, cards, buttons and keyboard shortcuts.

use bevy::prelude::*;
use bevy::ui_widgets::{Activate, ActivateOnPress, Button};
use rules::{HAND_SIZE, MAX_DAMAGE, Order, Robot, STEPS};

use crate::animation::Dashboard;
use crate::camera::ViewSettings;
use crate::layout::{GAP, Layout};
use crate::session::{NAMES, NewGame, PLAYER, Phase, Session, TurnPlayed, color};

const FONT: &[u8] = include_bytes!("../assets/fonts/DejaVuSans.ttf");
const BACKGROUND: Color = Color::srgb(0.12, 0.13, 0.16);
const CARD: Color = Color::srgb(0.88, 0.86, 0.79);
const EMPTY: Color = Color::srgb(0.20, 0.21, 0.25);
const LOCKED: Color = Color::srgb(0.45, 0.12, 0.12);
const ACCENT: Color = Color::srgb(0.98, 0.62, 0.12);
const TEXT: Color = Color::srgb(0.90, 0.90, 0.92);
const MUTED: Color = Color::srgb(0.60, 0.62, 0.67);
const INK: Color = Color::srgb(0.10, 0.10, 0.12);

const COMPACT_LOG_LINES: usize = 5;

#[derive(Component)]
struct PanelRoot;

/// The buttons of the toolbar stay in place while the turn runs: the panels are
/// rebuilt at each event, which would interrupt a tap.
#[derive(Component)]
struct ToolbarRoot;

#[derive(Component, Clone, Copy)]
enum Action {
    Card(usize),
    Step(usize),
    Launch,
    ShutDown,
    PlayAgain,
    Tilt,
    Follow,
    Speed,
}

pub struct InterfacePlugin;

impl Plugin for InterfacePlugin {
    fn build(&self, app: &mut App) {
        // The default Bevy font has no accented letters.
        app.world_mut()
            .resource_mut::<Assets<Font>>()
            .insert(AssetId::default(), Font::from_bytes(FONT.to_vec()))
            .expect("the default identifier is always valid");
        app.add_observer(handle_click)
            .add_systems(Update, handle_keys)
            .add_systems(
                PostUpdate,
                (
                    build_panels.run_if(
                        resource_changed::<Session>
                            .or_eager(resource_changed::<Dashboard>)
                            .or_eager(resource_changed::<Layout>)
                            .or_eager(state_changed::<Phase>),
                    ),
                    build_toolbar.run_if(
                        resource_changed::<ViewSettings>
                            .or_eager(resource_changed::<Session>)
                            .or_eager(resource_changed::<Layout>)
                            .or_eager(state_changed::<Phase>),
                    ),
                )
                    // Before the whole UI pipeline, so that new nodes are drawn at once.
                    .before(bevy::ui::UiSystems::Prepare)
                    // Bevy does not order this set after `Prepare`.
                    .before(bevy::ui::UiSystems::Stack),
            );
    }
}

#[expect(clippy::too_many_arguments, reason = "every parameter comes from Bevy")]
fn handle_click(
    click: On<Activate>,
    actions: Query<&Action>,
    phase: Res<State<Phase>>,
    mut session: ResMut<Session>,
    mut view: ResMut<ViewSettings>,
    mut next_phase: ResMut<NextState<Phase>>,
    mut turns: MessageWriter<TurnPlayed>,
    mut games: MessageWriter<NewGame>,
) {
    let Ok(action) = actions.get(click.entity) else {
        return;
    };
    match (action, phase.get()) {
        (Action::Tilt, _) => view.tilted = !view.tilted,
        (Action::Follow, _) => view.follow = view.follow.next(),
        (Action::Speed, _) => view.fast = !view.fast,
        (Action::Card(card), Phase::Programming) => session.toggle_card(*card),
        (Action::Step(step), Phase::Programming) => session.choices[*step] = None,
        (Action::Launch, Phase::Programming) => launch(&mut session, &mut next_phase, &mut turns),
        (Action::ShutDown, Phase::Programming) => session.shut_down = !session.shut_down,
        (Action::PlayAgain, Phase::Finished) => {
            games.write(NewGame);
        }
        _ => {}
    }
}

fn handle_keys(
    keys: Res<ButtonInput<KeyCode>>,
    phase: Res<State<Phase>>,
    mut session: ResMut<Session>,
    mut next_phase: ResMut<NextState<Phase>>,
    mut turns: MessageWriter<TurnPlayed>,
    mut games: MessageWriter<NewGame>,
) {
    const DIGITS: [(KeyCode, KeyCode); 9] = [
        (KeyCode::Digit1, KeyCode::Numpad1),
        (KeyCode::Digit2, KeyCode::Numpad2),
        (KeyCode::Digit3, KeyCode::Numpad3),
        (KeyCode::Digit4, KeyCode::Numpad4),
        (KeyCode::Digit5, KeyCode::Numpad5),
        (KeyCode::Digit6, KeyCode::Numpad6),
        (KeyCode::Digit7, KeyCode::Numpad7),
        (KeyCode::Digit8, KeyCode::Numpad8),
        (KeyCode::Digit9, KeyCode::Numpad9),
    ];
    let enter = keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter]);
    match phase.get() {
        Phase::Programming => {
            for (card, (digit, numpad)) in DIGITS.into_iter().enumerate() {
                if keys.any_just_pressed([digit, numpad]) {
                    session.toggle_card(card);
                }
            }
            if keys.just_pressed(KeyCode::Backspace) {
                session.take_back_last();
            }
            if keys.just_pressed(KeyCode::KeyH) {
                session.shut_down = !session.shut_down;
            }
            if enter {
                launch(&mut session, &mut next_phase, &mut turns);
            }
        }
        Phase::Running => {}
        Phase::Finished => {
            if enter {
                games.write(NewGame);
            }
        }
    }
}

fn launch(
    session: &mut Session,
    phase: &mut NextState<Phase>,
    turns: &mut MessageWriter<TurnPlayed>,
) {
    if let Some(turn) = session.launch() {
        turns.write(turn);
        phase.set(Phase::Running);
    }
}

fn symbol(order: Order) -> &'static str {
    match order {
        Order::FullThrottle => "↑↑↑",
        Order::Cruise => "↑↑",
        Order::Nudge => "↑",
        Order::SlideLeft => "←",
        Order::SlideRight => "→",
        Order::PivotLeft => "↶",
        Order::PivotRight => "↷",
        Order::UTurn => "↻",
        Order::Retreat => "↓",
    }
}

fn text(content: impl Into<String>, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(content),
        TextFont::from_font_size(size),
        TextColor(color),
        TextLayout {
            justify: Justify::Center,
            ..default()
        },
    )
}

fn build_panels(
    mut commands: Commands,
    old_panels: Query<Entity, With<PanelRoot>>,
    session: Res<Session>,
    dashboard: Res<Dashboard>,
    layout: Res<Layout>,
    phase: Res<State<Phase>>,
    next_phase: Res<NextState<Phase>>,
) {
    // The game is already one turn ahead when a turn starts: wait for the
    // phase change, or the next hand would show for one frame.
    if !matches!(*next_phase, NextState::Unchanged) {
        return;
    }
    for root in &old_panels {
        commands.entity(root).despawn();
    }
    commands
        .spawn((
            PanelRoot,
            Node {
                padding: UiRect::all(px(if layout.compact { GAP } else { 16.0 })),
                flex_direction: if layout.compact {
                    FlexDirection::Row
                } else {
                    FlexDirection::Column
                },
                column_gap: px(4),
                row_gap: px(10),
                ..area(layout.status)
            },
            BackgroundColor(BACKGROUND),
        ))
        .with_children(|p| {
            if layout.compact {
                compact_status(p, &session, &dashboard);
            } else {
                race_panel(p, &session, &dashboard);
            }
        });
    let style = TileStyle::new(&layout);
    commands
        .spawn((
            PanelRoot,
            Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                row_gap: px(style.row_gap),
                ..area(layout.controls)
            },
            BackgroundColor(BACKGROUND),
        ))
        .with_children(|p| match phase.get() {
            Phase::Programming => programming_panel(p, &session, style),
            Phase::Running => running_panel(p, &dashboard, style),
            Phase::Finished => finished_panel(p, &session, style),
        });
}

/// Node that fills an area of the window.
fn area(rect: Rect) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: px(rect.min.x),
        top: px(rect.min.y),
        width: px(rect.width()),
        height: px(rect.height()),
        overflow: Overflow::clip(),
        ..default()
    }
}

fn build_toolbar(
    mut commands: Commands,
    old_toolbars: Query<Entity, With<ToolbarRoot>>,
    view: Res<ViewSettings>,
    session: Res<Session>,
    phase: Res<State<Phase>>,
    layout: Res<Layout>,
) {
    for root in &old_toolbars {
        commands.entity(root).despawn();
    }
    let tilt = if view.tilted {
        "inclinée"
    } else {
        "de dessus"
    };
    let speed = if view.fast { "rapide" } else { "normale" };
    // Only a large window is likely to have a keyboard.
    let key = |name: &str| match layout.compact {
        true => String::new(),
        false => format!(" ({name})"),
    };
    let mut buttons = vec![
        (Action::Tilt, format!("Vue{}\n{tilt}", key("C"))),
        (
            Action::Follow,
            format!("Caméra{}\n{}", key("V"), view.follow.name()),
        ),
        (Action::Speed, format!("Vitesse\n{speed}")),
    ];
    if layout.compact {
        // While the turn runs, the game already knows the state of the next turn.
        let planned = match phase.get() {
            Phase::Programming => session.shut_down,
            _ => session.is_down(),
        };
        let state = if planned { "prévu" } else { "non" };
        buttons.push((Action::ShutDown, format!("Hors service\n{state}")));
    }
    commands
        .spawn((
            ToolbarRoot,
            Node {
                padding: UiRect::all(px(4)),
                column_gap: px(4),
                ..area(layout.toolbar)
            },
            BackgroundColor(BACKGROUND),
        ))
        .with_children(|p| {
            for (action, label) in buttons {
                p.spawn((
                    Button,
                    ActivateOnPress,
                    action,
                    Node {
                        flex_grow: 1.0,
                        flex_basis: px(0),
                        align_items: AlignItems::Center,
                        justify_content: JustifyContent::Center,
                        border_radius: BorderRadius::all(px(8)),
                        ..default()
                    },
                    BackgroundColor(EMPTY),
                ))
                .with_child(text(
                    label,
                    if layout.compact { 11.0 } else { 12.0 },
                    TEXT,
                ));
            }
        });
}

fn condition(robot: &Robot) -> String {
    if !robot.active {
        "Hors jeu".to_string()
    } else if robot.down {
        "Hors service".to_string()
    } else {
        format!("Dégâts {}/{MAX_DAMAGE}", robot.damage)
    }
}

/// One small box per robot, side by side.
fn compact_status(parent: &mut ChildSpawnerCommands, session: &Session, dashboard: &Dashboard) {
    let total = session.game.board().beacons().len();
    for (index, robot) in dashboard.robots.iter().enumerate() {
        let name = if index == PLAYER {
            "Vous"
        } else {
            NAMES[index]
        };
        let token = if index == dashboard.priority {
            " ★"
        } else {
            ""
        };
        let state = format!("Balises {}/{total}\n{}", robot.beacons, condition(robot));
        parent
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    flex_grow: 1.0,
                    flex_basis: px(0),
                    align_items: AlignItems::Center,
                    justify_content: JustifyContent::Center,
                    border: UiRect::left(px(4)),
                    ..default()
                },
                BorderColor::all(color(index)),
                BackgroundColor(EMPTY),
            ))
            .with_children(|p| {
                p.spawn(text(format!("{name}{token}"), 12.0, color(index)));
                p.spawn(text(state, 10.0, TEXT));
            });
    }
}

fn race_panel(parent: &mut ChildSpawnerCommands, session: &Session, dashboard: &Dashboard) {
    parent.spawn(text("Ferraille Express", 24.0, ACCENT));
    parent.spawn(text(format!("Tour {}", dashboard.turn), 16.0, MUTED));
    let total = session.game.board().beacons().len();
    for (index, robot) in dashboard.robots.iter().enumerate() {
        parent
            .spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::axes(px(10), px(6)),
                    border: UiRect::left(px(6)),
                    row_gap: px(2),
                    ..default()
                },
                BorderColor::all(color(index)),
                BackgroundColor(EMPTY),
            ))
            .with_children(|p| {
                let mut name = NAMES[index].to_string();
                if index == PLAYER {
                    name += " (vous)";
                }
                if index == dashboard.priority {
                    name += "  ★ jeton";
                }
                p.spawn(text(name, 16.0, color(index)));
                let state = format!("Balises {}/{total}   {}", robot.beacons, condition(robot));
                p.spawn(text(state, 14.0, TEXT));
            });
    }
    parent.spawn(text("Journal", 16.0, MUTED));
    for line in &dashboard.log {
        parent.spawn(text(line, 13.0, TEXT));
    }
}

/// Sizes that depend on the layout.
#[derive(Clone, Copy)]
struct TileStyle {
    compact: bool,
    size: Vec2,
    row_gap: f32,
    symbol: f32,
    name: f32,
}

impl TileStyle {
    fn new(layout: &Layout) -> Self {
        // A low tile has no room for a third line of text.
        let low = layout.tile.y < 66.0;
        Self {
            compact: layout.compact,
            size: layout.tile,
            row_gap: if layout.compact { GAP } else { 10.0 },
            symbol: if low { 18.0 } else { 24.0 },
            name: match (low, layout.compact) {
                (true, _) => 9.0,
                (false, true) => 10.0,
                (false, false) => 11.0,
            },
        }
    }

    fn row(self) -> Node {
        Node {
            column_gap: px(if self.compact { GAP } else { 8.0 }),
            align_items: AlignItems::Center,
            ..default()
        }
    }

    fn step_note(self, step: usize) -> String {
        match self.compact {
            true => (step + 1).to_string(),
            false => format!("étape {}", step + 1),
        }
    }
}

/// A card or a slot: symbol, name and small note.
fn tile(
    parent: &mut ChildSpawnerCommands,
    style: TileStyle,
    order: Option<Order>,
    note: &str,
    background: Color,
    border_tint: Color,
    action: Option<Action>,
) {
    let ink = if background == CARD { INK } else { TEXT };
    let mut tile = parent.spawn((
        Node {
            width: px(style.size.x),
            height: px(style.size.y),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            border: UiRect::all(px(3)),
            border_radius: BorderRadius::all(px(8)),
            ..default()
        },
        BackgroundColor(background),
        BorderColor::all(border_tint),
    ));
    if let Some(action) = action {
        tile.insert((Button, ActivateOnPress, action));
    }
    tile.with_children(|p| {
        if let Some(order) = order {
            p.spawn(text(symbol(order), style.symbol, ink));
            p.spawn(text(order.name(), style.name, ink));
        }
        // On a small tile, the position is enough to know the step or the card.
        if order.is_none() || !style.compact {
            p.spawn(text(note, 11.0, ink));
        }
    });
}

fn button(parent: &mut ChildSpawnerCommands, name: &str, active: bool, action: Action) {
    parent
        .spawn((
            Button,
            ActivateOnPress,
            action,
            Node {
                padding: UiRect::axes(px(18), px(14)),
                border_radius: BorderRadius::all(px(8)),
                ..default()
            },
            BackgroundColor(if active { ACCENT } else { EMPTY }),
        ))
        .with_child(text(name, 17.0, if active { INK } else { MUTED }));
}

fn launch_tile(parent: &mut ChildSpawnerCommands, style: TileStyle, active: bool) {
    parent
        .spawn((
            Button,
            ActivateOnPress,
            Action::Launch,
            Node {
                width: px(style.size.x),
                height: px(style.size.y),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                border_radius: BorderRadius::all(px(8)),
                ..default()
            },
            BackgroundColor(if active { ACCENT } else { EMPTY }),
        ))
        .with_child(text("Lancer", 15.0, if active { INK } else { MUTED }));
}

/// The robot of the player repairs itself: there is nothing to program.
fn repair_panel(parent: &mut ChildSpawnerCommands, session: &Session, style: TileStyle) {
    let size = if style.compact { 15.0 } else { 20.0 };
    parent.spawn(text(
        "Votre robot est hors service.\nIl se répare et ne bouge pas pendant ce tour.",
        size,
        TEXT,
    ));
    parent.spawn(style.row()).with_children(|p| {
        button(p, "Passer le tour", true, Action::Launch);
        if !style.compact {
            shut_down_button(p, session);
        }
    });
}

fn shut_down_button(parent: &mut ChildSpawnerCommands, session: &Session) {
    let name = if session.is_down() {
        "Rester hors service"
    } else {
        "Hors service"
    };
    let state = if session.shut_down { "prévu" } else { "non" };
    let name = format!("{name} : {state}");
    button(parent, &name, session.shut_down, Action::ShutDown);
}

fn programming_panel(parent: &mut ChildSpawnerCommands, session: &Session, style: TileStyle) {
    if session.is_down() {
        repair_panel(parent, session, style);
        return;
    }
    if !style.compact {
        parent.spawn(text(
            "Cliquez sur les cartes ou tapez leur numéro. Retour arrière : reprendre. Entrée : lancer. H : hors service au prochain tour.",
            13.0,
            MUTED,
        ));
    }
    parent.spawn(style.row()).with_children(|p| {
        for step in 0..STEPS {
            let note = style.step_note(step);
            let order = session.order(step);
            if session.locked(step).is_some() {
                tile(p, style, order, "bloqué", LOCKED, LOCKED, None);
                continue;
            }
            let background = if order.is_some() { CARD } else { EMPTY };
            let action = Some(Action::Step(step));
            tile(p, style, order, &note, background, MUTED, action);
        }
        if !style.compact {
            button(p, "Lancer", session.is_ready(), Action::Launch);
            shut_down_button(p, session);
        }
    });
    // A compact layout has two rows, and the launch button follows the last card.
    let columns = if style.compact { STEPS } else { HAND_SIZE };
    let cards = session.hand().len();
    let places = cards + usize::from(style.compact);
    for start in (0..places).step_by(columns) {
        parent.spawn(style.row()).with_children(|p| {
            for card in start..places.min(start + columns) {
                if card == cards {
                    launch_tile(p, style, session.is_ready());
                    continue;
                }
                let order = session.hand()[card];
                let placed = session.choices.contains(&Some(card));
                let (background, border_tint) = if placed {
                    (EMPTY, ACCENT)
                } else {
                    (CARD, CARD)
                };
                let note = (card + 1).to_string();
                let action = Some(Action::Card(card));
                tile(
                    p,
                    style,
                    Some(order),
                    &note,
                    background,
                    border_tint,
                    action,
                );
            }
        });
    }
}

fn running_panel(parent: &mut ChildSpawnerCommands, dashboard: &Dashboard, style: TileStyle) {
    if !style.compact {
        parent.spawn(text(
            "Votre programme. Gardez Espace enfoncée pour accélérer.",
            14.0,
            MUTED,
        ));
    }
    parent.spawn(style.row()).with_children(|p| {
        for (step, &order) in dashboard.program.iter().enumerate() {
            let active = dashboard.step == Some(step);
            let border_tint = if active { ACCENT } else { MUTED };
            let note = style.step_note(step);
            let (background, note) = match order {
                Some(_) => (CARD, note),
                None => (EMPTY, "hors\nservice".to_string()),
            };
            tile(p, style, order, &note, background, border_tint, None);
        }
    });
    if style.compact {
        // The full log has no room, so the last lines go under the program.
        parent
            .spawn(Node {
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                height: px(style.size.y * 2.0 + style.row_gap),
                ..default()
            })
            .with_children(|p| {
                let hidden = dashboard.log.len().saturating_sub(COMPACT_LOG_LINES);
                for line in dashboard.log.iter().skip(hidden) {
                    p.spawn(text(line, 13.0, TEXT));
                }
            });
    }
}

fn finished_panel(parent: &mut ChildSpawnerCommands, session: &Session, style: TileStyle) {
    let message = match session.game.winner() {
        Some(PLAYER) => "Vous gagnez la course !".to_string(),
        Some(robot) => format!("{} gagne la course.", NAMES[robot]),
        None => String::new(),
    };
    let size = if style.compact { 22.0 } else { 30.0 };
    parent.spawn(text(message, size, TEXT));
    button(parent, "Nouvelle course", true, Action::PlayAgain);
}
