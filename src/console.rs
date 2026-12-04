//! Cheat console: T or / opens it, Enter runs a command, Esc closes.

use std::f32::consts::PI;

use bevy::prelude::*;

use crate::{
    AppState, Creative, Mode,
    body::Body,
    items::{Inventory, Item},
    mobs::{MobKind, Summon},
    player::Player,
    sky::TimeOfDay,
    survival::{MAX_HEALTH, MAX_HUNGER, Vitals},
    terrain::{ARRIVAL, Terrain},
    ui::{self, TextField},
    worlds::CurrentWorld,
};

const HISTORY_LINES: usize = 10;

pub struct ConsolePlugin;

impl Plugin for ConsolePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ConsoleLog>()
            .add_systems(Update, open.run_if(in_state(Mode::Playing)))
            .add_systems(OnEnter(Mode::Console), spawn)
            .add_systems(Update, (submit, recall, close).run_if(in_state(Mode::Console)))
            .add_systems(OnExit(AppState::Game), |mut log: ResMut<ConsoleLog>| *log = ConsoleLog::default());
    }
}

#[derive(Resource, Default)]
struct ConsoleLog {
    lines: Vec<String>,
    commands: Vec<String>,
    recalled: Option<usize>,
}

#[derive(Component)]
struct LogText;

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
        "Введите help — список команд".to_string()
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
    ui::text_field(&mut commands, root, "/команда", true);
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
    let index = if keys.just_pressed(KeyCode::ArrowUp) {
        Some(log.recalled.map_or(len - 1, |i| i.saturating_sub(1)))
    } else if keys.just_pressed(KeyCode::ArrowDown) {
        log.recalled.map(|i| (i + 1).min(len - 1))
    } else {
        return;
    };
    if let Some(i) = index {
        log.recalled = Some(i);
        field.value = log.commands[i].clone();
    }
}

/// Everything commands can touch.
#[derive(bevy::ecs::system::SystemParam)]
struct World<'w, 's> {
    creative: ResMut<'w, Creative>,
    current: Option<ResMut<'w, CurrentWorld>>,
    inventory: ResMut<'w, Inventory>,
    vitals: ResMut<'w, Vitals>,
    time_of_day: ResMut<'w, TimeOfDay>,
    terrain: Res<'w, Terrain>,
    player: Single<'w, 's, (&'static mut Player, &'static mut Transform, Option<&'static mut Body>)>,
    log: ResMut<'w, ConsoleLog>,
    summons: MessageWriter<'w, Summon>,
    text: Single<'w, 's, &'static mut Text, With<LogText>>,
}

fn run(In(line): In<String>, mut world: World) {
    let reply = execute(&line, &mut world);
    let log = &mut world.log;
    log.lines.push(format!("> {line}"));
    log.lines.extend(reply.lines().map(String::from));
    let excess = log.lines.len().saturating_sub(HISTORY_LINES);
    log.lines.drain(..excess);
    world.text.0 = log.lines.join("\n");
}

const HELP: &str = "help · gamemode creative|survival · give <предмет> [кол-во] · items
time set day|night|noon|midnight|0..1 · tp <x> <y> <z> · tp spawn
heal · feed · kill · clear · seed · summon <моб> · locate [village|fortress|ancient_city|stronghold]
tp end · tp stronghold";

fn execute(line: &str, w: &mut World) -> String {
    let words: Vec<&str> = line.split_whitespace().collect();
    match words.as_slice() {
        ["help" | "помощь"] => HELP.into(),
        ["gamemode" | "gm", mode] => {
            let creative = match *mode {
                "creative" | "c" | "1" | "творческий" => true,
                "survival" | "s" | "0" | "выживание" => false,
                _ => return "Режимы: creative, survival".into(),
            };
            let Some(current) = &mut w.current else {
                return "В чужом мире режим выбирает хозяин".into();
            };
            current.info.creative = creative;
            current.touch();
            w.creative.0 = creative;
            if creative {
                "Творческий режим: двойной пробел — полёт, Shift — вниз"
            } else {
                "Режим выживания"
            }
            .into()
        }
        ["items"] => Item::ALL.iter().map(|i| i.id()).collect::<Vec<_>>().join(", "),
        ["give", name, rest @ ..] => {
            let Some(item) =
                Item::ALL.into_iter().find(|i| i.id() == *name || i.name().to_lowercase() == name.to_lowercase())
            else {
                return format!("Нет предмета «{name}». Список: items");
            };
            let count = match rest {
                [] => item.max_stack(),
                [n] => match n.parse::<u32>() {
                    Ok(n) if n > 0 => n.min(item.max_stack() * 36),
                    _ => return "Количество — положительное число".into(),
                },
                _ => return "give <предмет> [кол-во]".into(),
            };
            let lost = w.inventory.add(item, count);
            format!("Выдано: {} × {}{}", count - lost, item.name(), if lost > 0 { " (не всё влезло)" } else { "" })
        }
        ["time", "set", value] | ["time", value] => {
            let t = match *value {
                "day" | "день" => 0.08,
                "noon" | "полдень" => 0.25,
                "night" | "ночь" => 0.6,
                "midnight" | "полночь" => 0.75,
                v => match v.parse::<f32>() {
                    Ok(t) if (0.0..=1.0).contains(&t) => t,
                    _ => return "time set day|night|noon|midnight или число от 0 до 1".into(),
                },
            };
            w.time_of_day.0 = t;
            format!("Время: {t:.2}")
        }
        ["tp", "end" | "край"] => teleport(w, ARRIVAL + Vec3::Y * 0.5),
        ["tp", "stronghold" | "крепость"] => {
            let s = w.terrain.nearest_stronghold(w.player.1.translation.xz());
            teleport(w, s.portal + Vec3::new(0.0, 0.3, 5.0))
        }
        ["tp", "spawn"] => {
            let spawn = w.player.0.spawn;
            teleport(w, spawn)
        }
        ["tp", x, y, z] => match (x.parse::<f32>(), y.parse::<f32>(), z.parse::<f32>()) {
            (Ok(x), Ok(y), Ok(z)) => teleport(w, Vec3::new(x, y, z)),
            _ => "tp <x> <y> <z>".into(),
        },
        ["summon", name] => match MobKind::named(name) {
            Some(kind) => {
                let (player, transform, _) = &*w.player;
                let ahead = Quat::from_rotation_y(player.yaw) * Vec3::NEG_Z * 4.0;
                w.summons.write(Summon { kind, at: transform.translation + ahead + Vec3::Y, yaw: player.yaw + PI });
                format!("{kind:?}")
            }
            None => format!("Мобы: {}", MobKind::ALL.map(|k| format!("{k:?}").to_lowercase()).join(", ")),
        },
        ["heal"] => {
            w.vitals.health = MAX_HEALTH;
            "Здоровье восстановлено".into()
        }
        ["feed"] => {
            w.vitals.hunger = MAX_HUNGER;
            "Голод утолён".into()
        }
        ["kill"] => {
            w.vitals.damage(MAX_HEALTH * 10.0);
            "…".into()
        }
        ["clear"] => {
            *w.inventory = Inventory::default();
            "Инвентарь очищен".into()
        }
        ["locate" | "найти", "stronghold" | "твердыня"] => {
            let at = w.player.1.translation;
            let p = w.terrain.nearest_stronghold(at.xz()).portal;
            format!("Крепость: {:.0} {:.0} {:.0}, {:.0} м", p.x, p.y, p.z, p.xz().distance(at.xz()))
        }
        ["locate" | "найти", "village" | "деревня"] => {
            let at = w.player.1.translation;
            let reach = Vec2::splat(1200.0);
            let nearest = w
                .terrain
                .villages_near(at.xz() - reach, at.xz() + reach)
                .into_iter()
                .map(|v| v.center)
                .min_by(|a, b| a.distance(at).total_cmp(&b.distance(at)));
            match nearest {
                Some(p) => format!("Деревня: {:.0} {:.0} {:.0}, {:.0} м", p.x, p.y + 1.0, p.z, p.distance(at)),
                None => "Поблизости деревень нет".into(),
            }
        }
        ["locate" | "найти", "ancient_city" | "город"] => {
            let at = w.player.1.translation;
            match w.terrain.nearest_city(at) {
                Some(p) => format!("Древний город: {:.0} {:.0} {:.0}, {:.0} м", p.x, p.y + 1.0, p.z, p.distance(at)),
                None => "Поблизости древних городов нет".into(),
            }
        }
        ["locate" | "найти", "fortress" | "крепость"] => {
            let at = w.player.1.translation;
            let reach = Vec2::splat(1500.0);
            let nearest = w
                .terrain
                .fortresses_near(at.xz() - reach, at.xz() + reach)
                .into_iter()
                .map(|f| f.center)
                .min_by(|a, b| a.xz().distance(at.xz()).total_cmp(&b.xz().distance(at.xz())));
            match nearest {
                Some(p) => {
                    format!("Крепость: {:.0} {:.0} {:.0}, {:.0} м", p.x, p.y + 1.0, p.z, p.xz().distance(at.xz()))
                }
                None => "Поблизости крепостей нет".into(),
            }
        }
        ["locate" | "найти"] => {
            let at = w.player.1.translation;
            match w.terrain.nearest_ruin(at) {
                Some((name, p)) => format!("{name}: {:.0} {:.0} {:.0}, {:.0} м", p.x, p.y + 1.0, p.z, p.distance(at)),
                None => "Поблизости руин нет".into(),
            }
        }
        ["seed"] => format!("Сид мира: {}", w.terrain.seed()),
        _ => format!("Неизвестная команда «{line}». help — список команд"),
    }
}

fn teleport(w: &mut World, to: Vec3) -> String {
    let (_, transform, body) = &mut *w.player;
    transform.translation = to;
    if let Some(body) = body {
        body.velocity = Vec3::ZERO;
    }
    format!("Перемещение в {:.0} {:.0} {:.0}", to.x, to.y, to.z)
}
