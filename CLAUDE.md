# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

Ferraille Express is an original programmed-robot racing game in Rust with Bevy: one player against three bots. It shares only general mechanics with other games of the genre. Names, cards, boards, texts and art must stay original.

## Language

- Code, comments, file names and commit messages are in English.
- Text that the player sees is in French, in `src/`, in `web/index.html` and in `Order::name` (`crates/rules/src/cards.rs`).
- Rename files with `git mv`.

## Git

Commit after each completed change, without waiting for a request. First run the tests, clippy and `cargo fmt`. Make one commit per topic. Do not push.

## Commands

```sh
cargo run                                              # play (also: make)
cargo test --workspace                                 # all tests; without --workspace, the rules are skipped
cargo test -p rules a_wall_stops_a_laser               # one test
cargo test -p rules --test bot_games -- --nocapture    # 100 bot games, with balance numbers
cargo clippy --workspace --all-targets
cargo fmt
./web/build.sh                                         # web version in dist/ (ignored by git)
make serve                                             # serve dist/ on port 8000
```

A push to `main` publishes the web version on GitHub Pages (`.github/workflows/deploy.yml`).

`Makefile` is ignored by git, so a new clone does not have it. The web build needs the `wasm32-unknown-unknown` target and `wasm-bindgen-cli` in the exact version of `wasm-bindgen` in `Cargo.lock`.

## Architecture

The workspace has two crates. The dependency goes one way only:

- `crates/rules`: the rules in pure Rust, without Bevy. The same seed and the same programs always give the same game.
- `src/` (package `ferraille-express`): the Bevy application. It never computes a rule.

### A turn

1. `Session` (`src/session.rs`) holds the `Game` and the cards that the player chose. `Session::launch` asks `bot::choose` for the plans of the bots and calls `Game::play_turn`. A `Plan` is a program and the choice to go out of service for the next turn.
2. `play_turn` computes the whole turn at once and returns a `Vec<GameEvent>`, sent as a `TurnPlayed` message.
3. `src/animation.rs` plays these events one by one during `Phase::Running`.

During the animation, `Session.game` is therefore already one turn ahead. The interface and the camera must read the `Dashboard` resource, which advances event by event. A new `GameEvent` needs a duration, a motion and a `Dashboard` update in `animation.rs`.

The player is always robot 0 (`PLAYER`). `bot::choose` tries every program that the hand allows and ignores the other robots.

### Display

- `src/layout.rs` computes every screen area from the window size: wide, portrait or landscape. Panels and the 3D viewport use these areas, so position nothing with fixed coordinates elsewhere.
- `src/interface.rs` despawns and rebuilds the panels when their data changes. The toolbar has its own root, because a rebuild at each event would interrupt a tap. `build_panels` must run before `UiSystems::Prepare` and `UiSystems::Stack`, or panels flicker for one frame.
- `src/camera.rs` blends the board view and the chase view with one perspective camera. Do not switch to an orthographic projection: it needs other shaders, and the scene disappears while they compile. A second camera draws the interface on the whole window.
- `src/scene.rs` builds the board and the robots from simple shapes. One cell is one unit, x goes east, and north is towards -Z.

### Boards

Boards are text files in `assets/boards/`, included in the binary at compile time. The comments in `north_workshop.txt` describe the format, and `Board::parse` validates it.

## Constraints

- The game also runs in a browser with WebGL2. Use `web_time`, because the clock of `std::time` panics there.
- Buttons use `bevy::ui_widgets::Button` with `ActivateOnPress` and an `Activate` observer. `Interaction` is deprecated in Bevy 0.20.
- The bundled DejaVu Sans font replaces the default font of Bevy, which has no accented letters.
