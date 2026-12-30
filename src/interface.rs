//! Panels, cards, buttons and keyboard shortcuts.

use bevy::prelude::*;
use bevy::ui_widgets::{Activate, Button};
use rules::{BREAKDOWN_THRESHOLD, Order, STEPS};

use crate::animation::Dashboard;
use crate::camera::Follow;
use crate::session::{NAMES, NewGame, PLAYER, Phase, Session, TurnPlayed, color};

pub const RIGHT_WIDTH: f32 = 320.0;
pub const BOTTOM_HEIGHT: f32 = 236.0;

const FONT: &[u8] = include_bytes!("../assets/fonts/DejaVuSans.ttf");
const BACKGROUND: Color = Color::srgb(0.12, 0.13, 0.16);
const CARD: Color = Color::srgb(0.88, 0.86, 0.79);
const EMPTY: Color = Color::srgb(0.20, 0.21, 0.25);
const BROKEN: Color = Color::srgb(0.45, 0.12, 0.12);
const ACCENT: Color = Color::srgb(0.98, 0.62, 0.12);
const TEXT: Color = Color::srgb(0.90, 0.90, 0.92);
const MUTED: Color = Color::srgb(0.60, 0.62, 0.67);
const INK: Color = Color::srgb(0.10, 0.10, 0.12);

#[derive(Component)]
struct PanelRoot;

#[derive(Component, Clone, Copy)]
enum Action {
    Card(usize),
    Step(usize),
    Launch,
    PlayAgain,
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
                build_panels
                    .run_if(
                        resource_changed::<Session>
                            .or_eager(resource_changed::<Dashboard>)
                            .or_eager(resource_changed::<Follow>)
                            .or_eager(state_changed::<Phase>),
                    )
                    // Before the whole UI pipeline, so that new nodes are drawn at once.
                    .before(bevy::ui::UiSystems::Prepare)
                    // Bevy does not order this set after `Prepare`.
                    .before(bevy::ui::UiSystems::Stack),
            );
    }
}

fn handle_click(
    click: On<Activate>,
    actions: Query<&Action>,
    phase: Res<State<Phase>>,
    mut session: ResMut<Session>,
    mut next_phase: ResMut<NextState<Phase>>,
    mut turns: MessageWriter<TurnPlayed>,
    mut games: MessageWriter<NewGame>,
) {
    let Ok(action) = actions.get(click.entity) else {
        return;
    };
    match (action, phase.get()) {
        (Action::Card(card), Phase::Programming) => session.toggle_card(*card),
        (Action::Step(step), Phase::Programming) => session.choices[*step] = None,
        (Action::Launch, Phase::Programming) => launch(&mut session, &mut next_phase, &mut turns),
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
    follow: Res<Follow>,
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
                position_type: PositionType::Absolute,
                right: px(0),
                top: px(0),
                bottom: px(0),
                width: px(RIGHT_WIDTH),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(px(16)),
                row_gap: px(10),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(BACKGROUND),
        ))
        .with_children(|p| race_panel(p, &session, &dashboard, *follow));
    commands
        .spawn((
            PanelRoot,
            Node {
                position_type: PositionType::Absolute,
                left: px(0),
                right: px(RIGHT_WIDTH),
                bottom: px(0),
                height: px(BOTTOM_HEIGHT),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                row_gap: px(10),
                ..default()
            },
            BackgroundColor(BACKGROUND),
        ))
        .with_children(|p| match phase.get() {
            Phase::Programming => programming_panel(p, &session),
            Phase::Running => running_panel(p, &dashboard),
            Phase::Finished => finished_panel(p, &session),
        });
}

fn race_panel(
    parent: &mut ChildSpawnerCommands,
    session: &Session,
    dashboard: &Dashboard,
    follow: Follow,
) {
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
                let state = if robot.active {
                    format!(
                        "Balises {}/{total}   Dégâts {}/{BREAKDOWN_THRESHOLD}",
                        robot.beacons, robot.damage
                    )
                } else {
                    "Hors du plateau".to_string()
                };
                p.spawn(text(state, 14.0, TEXT));
            });
    }
    parent.spawn(text("Journal", 16.0, MUTED));
    for line in &dashboard.log {
        parent.spawn(text(line, 13.0, TEXT));
    }
    parent
        .spawn(Node {
            margin: UiRect::top(auto()),
            ..default()
        })
        .with_child(text(
            format!(
                "C : incliner le plateau\nV : caméra pendant le tour ({})",
                follow.name()
            ),
            13.0,
            MUTED,
        ));
}

fn row() -> Node {
    Node {
        column_gap: px(8),
        align_items: AlignItems::Center,
        ..default()
    }
}

/// A card or a slot: symbol, name and small note.
fn tile(
    parent: &mut ChildSpawnerCommands,
    order: Option<Order>,
    note: &str,
    background: Color,
    border_tint: Color,
    action: Option<Action>,
) {
    let ink = if background == CARD { INK } else { TEXT };
    let mut tile = parent.spawn((
        Node {
            width: px(92),
            height: px(82),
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
        tile.insert((Button, action));
    }
    tile.with_children(|p| {
        if let Some(order) = order {
            p.spawn(text(symbol(order), 24.0, ink));
            p.spawn(text(order.name(), 11.0, ink));
        }
        p.spawn(text(note, 11.0, ink));
    });
}

fn button(parent: &mut ChildSpawnerCommands, name: &str, active: bool, action: Action) {
    parent
        .spawn((
            Button,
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

fn programming_panel(parent: &mut ChildSpawnerCommands, session: &Session) {
    parent.spawn(text(
        "Cliquez sur les cartes ou tapez 1 à 9. Retour arrière reprend une carte, Entrée lance le tour.",
        13.0,
        MUTED,
    ));
    parent.spawn(row()).with_children(|p| {
        for step in 0..STEPS {
            let note = format!("étape {}", step + 1);
            if session.is_broken(step) {
                tile(p, None, &format!("{note}\nen panne"), BROKEN, BROKEN, None);
                continue;
            }
            let order = session.choices[step].map(|card| session.hand()[card]);
            let background = if order.is_some() { CARD } else { EMPTY };
            tile(p, order, &note, background, MUTED, Some(Action::Step(step)));
        }
        button(p, "Lancer", session.is_ready(), Action::Launch);
    });
    parent.spawn(row()).with_children(|p| {
        for (card, &order) in session.hand().iter().enumerate() {
            let placed = session.choices.contains(&Some(card));
            let (background, border_tint) = if placed {
                (EMPTY, ACCENT)
            } else {
                (CARD, CARD)
            };
            let note = (card + 1).to_string();
            tile(
                p,
                Some(order),
                &note,
                background,
                border_tint,
                Some(Action::Card(card)),
            );
        }
    });
}

fn running_panel(parent: &mut ChildSpawnerCommands, dashboard: &Dashboard) {
    parent.spawn(text(
        "Votre programme. Gardez Espace enfoncée pour accélérer.",
        14.0,
        MUTED,
    ));
    parent.spawn(row()).with_children(|p| {
        for (step, &order) in dashboard.program.iter().enumerate() {
            let active = dashboard.step == Some(step);
            let border_tint = if active { ACCENT } else { MUTED };
            let (background, note) = match order {
                Some(_) => (CARD, format!("étape {}", step + 1)),
                None => (BROKEN, format!("étape {}\nen panne", step + 1)),
            };
            tile(p, order, &note, background, border_tint, None);
        }
    });
}

fn finished_panel(parent: &mut ChildSpawnerCommands, session: &Session) {
    let message = match session.game.winner() {
        Some(PLAYER) => "Vous gagnez la course !".to_string(),
        Some(robot) => format!("{} gagne la course.", NAMES[robot]),
        None => String::new(),
    };
    parent.spawn(text(message, 30.0, TEXT));
    button(parent, "Nouvelle course", true, Action::PlayAgain);
}
