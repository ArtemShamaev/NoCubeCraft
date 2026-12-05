//! Cheat console: T or / opens it, Enter runs a command, Tab completes, Esc closes.

mod commands;
mod complete;
mod parse;

use bevy::prelude::*;

pub use commands::run;
use complete::Tab;

use crate::{
    AppState, Mode,
    ui::{self, TextField},
};

const HISTORY_LINES: usize = 14;
/// A `fill` line with its material is longer than a text field usually allows.
const LINE_LENGTH: usize = 120;

pub struct ConsolePlugin;

impl Plugin for ConsolePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ConsoleLog>()
            .add_systems(Update, open.run_if(in_state(Mode::Playing)))
            .add_systems(OnEnter(Mode::Console), spawn)
            .add_systems(Update, (submit, recall, tab, show_log, show_hint).run_if(in_state(Mode::Console)))
            .add_systems(Update, close.run_if(in_state(Mode::Console)))
            .add_systems(OnExit(AppState::Game), |mut log: ResMut<ConsoleLog>| *log = ConsoleLog::default());
    }
}

#[derive(Resource, Default)]
struct ConsoleLog {
    lines: Vec<String>,
    commands: Vec<String>,
    recalled: Option<usize>,
    tab: Tab,
}

impl ConsoleLog {
    /// Adds lines, forgetting the oldest ones.
    fn push(&mut self, text: impl IntoIterator<Item = String>) {
        self.lines.extend(text);
        let excess = self.lines.len().saturating_sub(HISTORY_LINES);
        self.lines.drain(..excess);
    }
}

#[derive(Component)]
struct LogText;

/// The syntax of the command being typed.
#[derive(Component)]
struct Hint;

fn open(keys: Res<ButtonInput<KeyCode>>, mut mode: ResMut<NextState<Mode>>) {
    if keys.any_just_pressed([KeyCode::KeyT, KeyCode::Slash]) {
        mode.set(Mode::Console);
    }
}

fn close(keys: Res<ButtonInput<KeyCode>>, mut mode: ResMut<NextState<Mode>>) {
    if keys.just_pressed(KeyCode::Escape) {
        mode.set(Mode::Playing);
    }
}

fn spawn(mut commands: Commands, log: Res<ConsoleLog>) {
    let root = commands
        .spawn((
            DespawnOnExit(Mode::Console),
            Node {
                position_type: PositionType::Absolute,
                left: px(12),
                bottom: px(150),
                width: px(620),
                flex_direction: FlexDirection::Column,
                row_gap: px(6),
                padding: UiRect::all(px(10)),
                border_radius: BorderRadius::all(px(8)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6)),
            GlobalZIndex(8),
        ))
        .id();
    let help = if log.lines.is_empty() {
        "Введите help — список команд, Tab — подсказка".to_string()
    } else {
        log.lines.join("\n")
    };
    commands.spawn((
        LogText,
        Text::new(help),
        TextFont { font_size: FontSize::Px(15.0), ..default() },
        TextColor(Color::srgba(1.0, 1.0, 1.0, 0.85)),
        ChildOf(root),
    ));
    commands.spawn((
        Hint,
        Text::default(),
        TextFont { font_size: FontSize::Px(14.0), ..default() },
        TextColor(Color::srgba(1.0, 1.0, 1.0, 0.45)),
        ChildOf(root),
    ));
    let field = ui::text_field(&mut commands, root, "/команда", true);
    commands.entity(field).entry::<TextField>().and_modify(|mut f| f.max_len = LINE_LENGTH);
}

fn submit(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    mut field: Single<&mut TextField>,
    mut log: ResMut<ConsoleLog>,
) {
    if !keys.just_pressed(KeyCode::Enter) {
        return;
    }
    let line = field.value.trim().trim_start_matches('/').to_string();
    field.value.clear();
    if line.is_empty() {
        return;
    }
    log.commands.push(line.clone());
    log.recalled = None;
    commands.run_system_cached_with(run, line);
}

/// Up and down arrows walk through earlier commands.
fn recall(keys: Res<ButtonInput<KeyCode>>, mut log: ResMut<ConsoleLog>, mut field: Single<&mut TextField>) {
    let len = log.commands.len();
    if len == 0 {
        return;
    }
    if keys.just_pressed(KeyCode::ArrowUp) {
        let i = log.recalled.map_or(len - 1, |i| i.saturating_sub(1));
        log.recalled = Some(i);
        field.value = log.commands[i].clone();
    } else if keys.just_pressed(KeyCode::ArrowDown)
        && let Some(i) = log.recalled
    {
        // Past the newest one the line is empty again.
        log.recalled = (i + 1 < len).then_some(i + 1);
        field.value = log.recalled.map_or(String::new(), |i| log.commands[i].clone());
    }
}

/// Tab completes the word being typed; pressed again it cycles through the candidates.
fn tab(keys: Res<ButtonInput<KeyCode>>, mut log: ResMut<ConsoleLog>, mut field: Single<&mut TextField>) {
    if !keys.just_pressed(KeyCode::Tab) {
        return;
    }
    let Some(pressed) = log.tab.press(&field.value) else { return };
    field.value = pressed.line;
    if let Some(listing) = pressed.listing {
        log.push([listing]);
    }
}

fn show_log(log: Res<ConsoleLog>, mut text: Single<&mut Text, With<LogText>>) {
    if log.is_changed() && !log.lines.is_empty() {
        text.0 = log.lines.join("\n");
    }
}

fn show_hint(field: Single<&TextField>, mut hint: Single<&mut Text, With<Hint>>) {
    let usage = commands::usage(&field.value).unwrap_or_default();
    if hint.0 != usage {
        hint.0 = usage.to_string();
    }
}
