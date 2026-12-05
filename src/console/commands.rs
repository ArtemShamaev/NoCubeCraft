//! What the console's commands do.

use std::f32::consts::PI;

use std::sync::Arc;

use bevy::prelude::*;
use bevy_replicon::prelude::ClientState;

use super::{
    ConsoleLog,
    parse::{self, Found, MAX_FILL, MAX_GUEST_FILL, trimmed},
};
use crate::{
    Creative,
    body::Body,
    items::Inventory,
    mobs::{Mob, MobKind, Summon},
    net,
    player::{self, Player},
    portals,
    rules::Rules,
    sky::TimeOfDay,
    survival::{MAX_HEALTH, MAX_HUNGER, Vitals},
    terrain::{ARRIVAL, Block, CELL, Material, Terrain, Village, is_end, is_nether, linked},
    worlds::CurrentWorld,
};

/// Every command with its syntax, for `help`, Tab and the hint. A new command goes in here too.
pub const COMMANDS: &[(&str, &str)] = &[
    ("help", "help [команда]"),
    ("gamemode", "gamemode creative|survival"),
    ("give", "give <предмет> [кол-во] — id или русское название, например give алмазная кирка"),
    ("items", "items [часть названия] — найти предмет"),
    ("time", "time set day|noon|night|midnight|0..1 · time add <0..1> · time stop|run"),
    (
        "tp",
        "tp <x> <y> <z> (можно ~ и ~5) · tp spawn|end|nether|overworld|village|ruins|dungeon|stronghold|fortress|bastion|ancient_city|end_city",
    ),
    ("locate", "locate [village|ruins|dungeon|stronghold|fortress|bastion|ancient_city|end_city] — где ближайшее место"),
    ("summon", "summon <моб> [кол-во, до 50]"),
    ("kill", "kill · kill mobs (враги в 128 м) · kill all (все в 128 м) · kill <моб>"),
    ("heal", "heal — полное здоровье"),
    ("feed", "feed — утолить голод"),
    ("clear", "clear — очистить инвентарь"),
    ("seed", "seed — сид мира"),
    ("fly", "fly [on|off] — полёт и в выживании (двойной пробел)"),
    ("god", "god [on|off] — без урона и голода"),
    ("gamerule", "gamerule keepInventory|mobSpawning true|false"),
    ("difficulty", "difficulty peaceful|normal"),
    ("setblock", "setblock <x> <y> <z> <материал> — блок 1 м, ~ — от вас"),
    ("fill", "fill <x1> <y1> <z1> <x2> <y2> <z2> <материал|air> — до 32768 м³"),
];
/// What `locate` and `tp` can look for besides coordinates. A new place goes in here too.
pub const LOCATE: &[&str] = &["village", "ruins", "dungeon", "stronghold", "fortress", "bastion", "ancient_city", "end_city"];
pub const PLACES: &[&str] =
    &["spawn", "end", "nether", "overworld", "village", "ruins", "dungeon", "stronghold", "fortress", "bastion", "ancient_city", "end_city"];
const ALIASES: &[(&str, &str)] = &[("gm", "gamemode"), ("помощь", "help"), ("найти", "locate")];
/// Most creatures a single `summon` makes.
const MAX_SUMMON: u32 = 50;
/// How far `kill` reaches.
const KILL_RANGE: f32 = 128.0;

/// The full name of a command, typed in full or by its short name; empty if it is none.
pub fn canonical(word: &str) -> &'static str {
    let word = word.to_lowercase();
    if let Some((name, _)) = COMMANDS.iter().find(|(name, _)| *name == word) {
        return name;
    }
    ALIASES.iter().find(|(alias, _)| *alias == word).map_or("", |(_, name)| name)
}

/// How to use a command, typed in full or by its short name.
fn syntax(word: &str) -> Option<&'static str> {
    COMMANDS.iter().find(|(name, _)| *name == canonical(word)).map(|(_, usage)| *usage)
}

/// The syntax of the command a line starts with, if the first word names one (or starts only one).
pub fn usage(line: &str) -> Option<&'static str> {
    let word = line.trim_start().trim_start_matches('/').split_whitespace().next()?.to_lowercase();
    if let Some(usage) = syntax(&word) {
        return Some(usage);
    }
    let mut fits = COMMANDS.iter().filter(|(name, _)| name.starts_with(&word));
    match (fits.next(), fits.next()) {
        (Some((_, usage)), None) => Some(usage),
        _ => None,
    }
}

/// Everything commands can touch.
#[derive(bevy::ecs::system::SystemParam)]
pub struct World<'w, 's> {
    creative: ResMut<'w, Creative>,
    current: Option<ResMut<'w, CurrentWorld>>,
    inventory: ResMut<'w, Inventory>,
    vitals: ResMut<'w, Vitals>,
    time_of_day: ResMut<'w, TimeOfDay>,
    rules: ResMut<'w, Rules>,
    terrain: ResMut<'w, Terrain>,
    /// The player's entity comes last, so that what other commands read stays at the same place.
    player:
        Single<'w, 's, (&'static mut Player, &'static mut Transform, Option<&'static mut Body>, Entity), With<Player>>,
    mobs: Query<'w, 's, (&'static mut Mob, &'static Transform), Without<Player>>,
    log: ResMut<'w, ConsoleLog>,
    summons: MessageWriter<'w, Summon>,
    commands: Commands<'w, 's>,
    client: Res<'w, State<ClientState>>,
}

/// Runs one line, as typed in the console or by the devtools.
pub fn run(In(line): In<String>, mut world: World) {
    let line = line.trim().trim_start_matches('/').to_string();
    let reply = execute(&line, &mut world);
    world.log.push([format!("> {line}")].into_iter().chain(reply.lines().map(String::from)));
}

impl World<'_, '_> {
    /// Changing what everyone shares is for the host: a guest gets this to read instead.
    fn refuse_guest(&self, what: &str) -> Option<String> {
        net::is_guest(&self.client).then(|| format!("Только хозяин мира может {what}"))
    }
}

fn execute(line: &str, w: &mut World) -> String {
    let line = line.to_lowercase();
    let words: Vec<&str> = line.split_whitespace().collect();
    match words.as_slice() {
        ["help" | "помощь"] => {
            let names: Vec<_> = COMMANDS.iter().map(|(name, _)| *name).collect();
            format!(
                "Команды (help <команда> — как пользоваться):\n{}",
                names.chunks(10).map(|c| c.join(" · ")).collect::<Vec<_>>().join("\n")
            )
        }
        ["help" | "помощь", name] => match syntax(name) {
            Some(usage) => usage.to_string(),
            None => format!("Нет команды «{name}». help — список"),
        },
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
        ["items", filter @ ..] => {
            let wanted = filter.join(" ");
            let names: Vec<String> = parse::items()
                .into_iter()
                .filter(|e| e.id.replace('_', " ").contains(&wanted) || e.name.contains(&wanted))
                .map(|e| format!("{} ({})", e.id, e.name))
                .collect();
            if names.is_empty() { format!("Нет предмета «{wanted}»") } else { trimmed(&names, 8) }
        }
        ["give", rest @ ..] if !rest.is_empty() => {
            let (name, count) = parse::name_and_count(rest);
            let item = match parse::find(&parse::items(), &name) {
                Found::One(item) => item,
                Found::Many(names) => return format!("Неоднозначно: {}", trimmed(&names, 8)),
                Found::None => return format!("Нет предмета «{name}». Список: items"),
            };
            let count = match count.map(str::parse::<u32>) {
                None => item.max_stack(),
                Some(Ok(n)) if n > 0 => n.min(item.max_stack() * 36),
                Some(_) => return "Количество — положительное число".into(),
            };
            let lost = w.inventory.add(item, count);
            format!("Выдано: {} × {}{}", count - lost, item.name(), if lost > 0 { " (не всё влезло)" } else { "" })
        }
        ["time"] => {
            format!("Время: {:.2}{}", w.time_of_day.0, if w.rules.daylight_frozen { " (остановлено)" } else { "" })
        }
        ["time", _, ..] if net::is_guest(&w.client) => "Только хозяин мира может менять время".into(),
        ["time", "stop"] => {
            w.rules.daylight_frozen = true;
            "Время остановлено".into()
        }
        ["time", "run"] => {
            w.rules.daylight_frozen = false;
            "Время идёт".into()
        }
        ["time", "add", value] => match value.parse::<f32>() {
            Ok(add) if (0.0..=1.0).contains(&add) => {
                w.time_of_day.0 = (w.time_of_day.0 + add).fract();
                format!("Время: {:.2}", w.time_of_day.0)
            }
            _ => "time add <число от 0 до 1>".into(),
        },
        ["time", "set", value] | ["time", value] => match parse::time_of_day(value) {
            Some(t) => {
                w.time_of_day.0 = t;
                format!("Время: {t:.2}")
            }
            None => "time set day|night|noon|midnight или число от 0 до 1".into(),
        },
        ["tp", "spawn"] => {
            let spawn = w.player.0.spawn;
            teleport(w, spawn)
        }
        ["tp", "end" | "край"] => teleport(w, ARRIVAL + Vec3::Y * 0.5),
        ["tp", "end_city" | "город_края"] => match end_city_landing(w) {
            Some(at) => teleport(w, at + Vec3::Y * 0.1),
            None => "Городов Края не нашлось".into(),
        },
        ["tp", "stronghold" | "твердыня"] => {
            let s = w.terrain.nearest_stronghold(w.player.1.translation.xz());
            teleport(w, s.portal + Vec3::new(0.0, 0.3, 5.0))
        }
        ["tp", "fortress" | "крепость"] => {
            let at = w.player.1.translation;
            match find_fortress(&w.terrain, at) {
                Some(p) => teleport(w, p + Vec3::Y * 0.5),
                None => "Поблизости крепостей нет".into(),
            }
        }
        ["tp", "bastion" | "бастион"] => {
            let at = w.player.1.translation;
            match find_bastion(&w.terrain, at) {
                Some(p) => teleport(w, p + Vec3::Y * 0.5),
                None => "Поблизости бастионов нет".into(),
            }
        }
        ["tp", "ancient_city" | "город"] => {
            let at = w.player.1.translation;
            match w.terrain.nearest_city(at) {
                Some(p) => teleport(w, p + Vec3::Y),
                None => "Поблизости древних городов нет".into(),
            }
        }
        ["tp", "nether"] => {
            let at = w.player.1.translation;
            if is_nether(at) {
                return "Вы уже в Незере".into();
            }
            let to = portals::nether_site(&w.terrain, linked(at));
            teleport(w, to)
        }
        ["tp", "overworld"] => {
            let at = w.player.1.translation;
            if is_end(at) {
                let spawn = w.player.0.spawn;
                return teleport(w, spawn);
            }
            if !is_nether(at) {
                return "Вы уже в обычном мире".into();
            }
            let to = portals::overworld_site(&w.terrain, linked(at));
            teleport(w, to)
        }
        ["tp", "village" | "деревня"] => {
            let at = w.player.1.translation;
            match find_village(&w.terrain, at) {
                Some(village) => {
                    let to = outside_well(&w.terrain, &village);
                    teleport(w, to)
                }
                None => "Поблизости деревень нет".into(),
            }
        }
        ["tp", "ruins" | "руины"] => {
            let at = w.player.1.translation;
            match find_ruins(&w.terrain, at) {
                Some((_, p)) => teleport(w, p + Vec3::Y),
                None => "Поблизости руин нет".into(),
            }
        }
        ["tp", "dungeon" | "подземелье"] => {
            let at = w.player.1.translation;
            match w.terrain.nearest_dungeon(at) {
                Some(p) => teleport(w, p + Vec3::Y * 0.3),
                None => "Поблизости подземелий нет".into(),
            }
        }
        ["tp", x, y, z] => match parse::point(&[x, y, z], w.player.1.translation) {
            Some(to) => teleport(w, to),
            None => "tp <x> <y> <z>, можно ~ и ~5".into(),
        },
        ["summon", name, rest @ ..] => {
            let kind = match parse::find(&parse::mobs(), name) {
                Found::One(kind) => kind,
                Found::Many(names) => return format!("Неоднозначно: {}", trimmed(&names, 8)),
                Found::None => {
                    let all: Vec<_> = parse::mobs().into_iter().map(|e| e.id).collect();
                    return format!("Мобы: {}", all.join(", "));
                }
            };
            let count = match rest {
                [] => 1,
                [n] => match n.parse::<u32>() {
                    Ok(n) if n > 0 => n.min(MAX_SUMMON),
                    _ => return "Количество — положительное число".into(),
                },
                _ => return "summon <моб> [кол-во]".into(),
            };
            let (player, transform, ..) = &*w.player;
            let ahead = Quat::from_rotation_y(player.yaw) * Vec3::NEG_Z * 4.0;
            let center = transform.translation + ahead + Vec3::Y;
            for i in 0..count {
                // A spiral, so that they don't land on top of each other.
                let (angle, radius) = (i as f32 * 2.4, 0.7 * (i as f32).sqrt());
                let at = center + Vec3::new(angle.cos(), 0.0, angle.sin()) * radius;
                w.summons.write(Summon { kind, at, yaw: player.yaw + PI });
            }
            format!("Призвано: {count} × {}", crate::items::snake_case(&format!("{kind:?}")))
        }
        ["heal"] => {
            w.vitals.health = MAX_HEALTH;
            "Здоровье восстановлено".into()
        }
        ["feed"] => {
            w.vitals.hunger = MAX_HUNGER;
            "Голод утолён".into()
        }
        ["kill"] => {
            // Not through `damage`: not even `god` saves from this.
            w.vitals.health = 0.0;
            "…".into()
        }
        ["kill", group @ ("mobs" | "all")] => {
            if let Some(refusal) = w.refuse_guest("убивать существ") {
                return refusal;
            }
            let all = *group == "all";
            let killed = kill(w, |mob| !mob.tame && (all || mob.kind.monster()));
            format!("Убито: {killed}")
        }
        ["kill", name] => {
            if let Some(refusal) = w.refuse_guest("убивать существ") {
                return refusal;
            }
            match parse::find(&parse::mobs(), name) {
                Found::One(kind) => {
                    let killed = kill(w, |mob| !mob.tame && mob.kind == kind);
                    format!("Убито: {killed}")
                }
                Found::Many(names) => format!("Неоднозначно: {}", trimmed(&names, 8)),
                Found::None => "kill · kill mobs · kill all · kill <моб>".into(),
            }
        }
        ["clear"] => {
            *w.inventory = Inventory::default();
            "Инвентарь очищен".into()
        }
        ["fly", rest @ ..] => {
            let Some(on) = switch(rest, w.rules.fly) else { return "fly [on|off]".into() };
            w.rules.fly = on;
            if on {
                "Полёт включён: двойной пробел — взлететь, Shift — вниз"
            } else {
                "Полёт выключен"
            }
            .into()
        }
        ["god", rest @ ..] => {
            let Some(on) = switch(rest, w.vitals.god) else { return "god [on|off]".into() };
            w.vitals.god = on;
            if on {
                "Бессмертие включено: ни урона, ни голода"
            } else {
                "Бессмертие выключено"
            }
            .into()
        }
        ["gamerule"] => format!("keepInventory: {} · mobSpawning: {}", w.rules.keep_inventory, w.rules.mob_spawning),
        ["gamerule", rule, value] => {
            if let Some(refusal) = w.refuse_guest("менять правила") {
                return refusal;
            }
            let Some(value) = parse::on_off(value) else { return "Значение: true или false".into() };
            match *rule {
                "keepinventory" => w.rules.keep_inventory = value,
                "mobspawning" => w.rules.mob_spawning = value,
                _ => return "Правила: keepInventory, mobSpawning".into(),
            }
            format!("{rule}: {value}")
        }
        ["difficulty"] => format!("Сложность: {}", if w.rules.peaceful { "peaceful" } else { "normal" }),
        ["difficulty", level] => {
            if let Some(refusal) = w.refuse_guest("менять сложность") {
                return refusal;
            }
            match *level {
                "peaceful" | "p" | "0" | "мирная" => {
                    w.rules.peaceful = true;
                    let gone = kill_all(
                        w,
                        // The dragon stays: the fight in the End depends on it.
                        |mob| !mob.tame && mob.kind.monster() && mob.kind != MobKind::EnderDragon,
                        f32::INFINITY,
                    );
                    format!(
                        "Мирная сложность: врагов нет{}",
                        if gone > 0 { format!(" (убрано: {gone})") } else { String::new() }
                    )
                }
                "normal" | "n" | "2" | "обычная" => {
                    w.rules.peaceful = false;
                    "Обычная сложность".into()
                }
                _ => "difficulty peaceful|normal".into(),
            }
        }
        ["setblock", x, y, z, name @ ..] if !name.is_empty() => {
            let here = w.player.1.translation;
            match parse::point(&[x, y, z], here) {
                Some(at) => fill(w, at, at, &name.join(" ")),
                None => "setblock <x> <y> <z> <материал>".into(),
            }
        }
        ["fill", x1, y1, z1, x2, y2, z2, name @ ..] if !name.is_empty() => {
            let here = w.player.1.translation;
            match (parse::point(&[x1, y1, z1], here), parse::point(&[x2, y2, z2], here)) {
                (Some(a), Some(b)) => fill(w, a, b, &name.join(" ")),
                _ => "fill <x1> <y1> <z1> <x2> <y2> <z2> <материал>".into(),
            }
        }
        ["locate" | "найти", "end_city" | "город_края"] => {
            let at = w.player.1.translation;
            match end_city_landing(w) {
                Some(p) => format!("Город Края: {:.0} {:.0} {:.0}, {:.0} м", p.x, p.y, p.z, p.xz().distance(at.xz())),
                None => "Городов Края не нашлось".into(),
            }
        }
        ["locate" | "найти", "stronghold" | "твердыня"] => {
            let at = w.player.1.translation;
            let p = w.terrain.nearest_stronghold(at.xz()).portal;
            format!("Твердыня: {:.0} {:.0} {:.0}, {:.0} м", p.x, p.y, p.z, p.xz().distance(at.xz()))
        }
        ["locate" | "найти", "fortress" | "крепость"] => {
            let at = w.player.1.translation;
            match find_fortress(&w.terrain, at) {
                Some(p) => {
                    format!("Крепость: {:.0} {:.0} {:.0}, {:.0} м", p.x, p.y + 1.0, p.z, p.xz().distance(at.xz()))
                }
                None => "Поблизости крепостей нет".into(),
            }
        }
        ["locate" | "найти", "bastion" | "бастион"] => {
            let at = w.player.1.translation;
            match find_bastion(&w.terrain, at) {
                Some(p) => {
                    format!("Бастион: {:.0} {:.0} {:.0}, {:.0} м", p.x, p.y + 1.0, p.z, p.xz().distance(at.xz()))
                }
                None => "Поблизости бастионов нет".into(),
            }
        }
        ["locate" | "найти", "dungeon" | "подземелье"] => {
            let at = w.player.1.translation;
            match w.terrain.nearest_dungeon(at) {
                Some(p) => format!("Подземелье: {:.0} {:.0} {:.0}, {:.0} м", p.x, p.y, p.z, p.distance(at)),
                None => "Поблизости подземелий нет".into(),
            }
        }
        ["locate" | "найти", "ancient_city" | "город"] => {
            let at = w.player.1.translation;
            match w.terrain.nearest_city(at) {
                Some(p) => format!("Древний город: {:.0} {:.0} {:.0}, {:.0} м", p.x, p.y + 1.0, p.z, p.distance(at)),
                None => "Поблизости древних городов нет".into(),
            }
        }
        ["locate" | "найти", "village" | "деревня"] => {
            let at = w.player.1.translation;
            match find_village(&w.terrain, at) {
                Some(village) => {
                    let p = village.center;
                    format!("Деревня: {:.0} {:.0} {:.0}, {:.0} м", p.x, p.y + 1.0, p.z, p.distance(at))
                }
                None => "Поблизости деревень нет".into(),
            }
        }
        ["locate" | "найти"] | ["locate" | "найти", "ruins" | "руины"] => {
            let at = w.player.1.translation;
            match find_ruins(&w.terrain, at) {
                Some((name, p)) => format!("{name}: {:.0} {:.0} {:.0}, {:.0} м", p.x, p.y + 1.0, p.z, p.distance(at)),
                None => "Поблизости руин нет".into(),
            }
        }
        ["seed"] => format!("Сид мира: {}", w.terrain.seed()),
        // A known command whose arguments don't fit: show how it goes.
        _ => match words.first().and_then(|word| syntax(word)) {
            Some(usage) => usage.to_string(),
            None => format!("Неизвестная команда «{line}». help — список команд"),
        },
    }
}

/// `on`, `off` or nothing (flip it).
fn switch(words: &[&str], now: bool) -> Option<bool> {
    match words {
        [] => Some(!now),
        [word] => parse::on_off(word),
        _ => None,
    }
}

/// The closest village to a point.
fn find_village(terrain: &Terrain, at: Vec3) -> Option<Arc<Village>> {
    // The Nether lies far off the overworld's map, and the End has no villages.
    if is_nether(at) || is_end(at) {
        return None;
    }
    let reach = Vec2::splat(1200.0);
    terrain
        .villages_near(at.xz() - reach, at.xz() + reach)
        .into_iter()
        .min_by(|a, b| a.center.distance(at).total_cmp(&b.center.distance(at)))
}

/// On the ground just beside the well, which is in the middle of every village.
fn outside_well(terrain: &Terrain, village: &Village) -> Vec3 {
    let (x, z) = (village.buildings[0].max.x as f32 + 0.5, village.center.z);
    Vec3::new(x, terrain.ground_below(Vec3::new(x, village.center.y + 6.0, z)), z)
}

/// The middle of the nearest Nether fortress.
fn find_fortress(terrain: &Terrain, at: Vec3) -> Option<Vec3> {
    let reach = Vec2::splat(1500.0);
    terrain
        .fortresses_near(at.xz() - reach, at.xz() + reach)
        .into_iter()
        .map(|f| f.center)
        .min_by(|a, b| a.xz().distance(at.xz()).total_cmp(&b.xz().distance(at.xz())))
}

/// The middle of the nearest Nether bastion's keep.
fn find_bastion(terrain: &Terrain, at: Vec3) -> Option<Vec3> {
    let reach = Vec2::splat(2500.0);
    terrain
        .bastions_near(at.xz() - reach, at.xz() + reach)
        .into_iter()
        .map(|b| b.center)
        .min_by(|a, b| a.xz().distance(at.xz()).total_cmp(&b.xz().distance(at.xz())))
}

/// The closest ruin to a point: what it is, and the middle of its floor.
fn find_ruins(terrain: &Terrain, at: Vec3) -> Option<(&'static str, Vec3)> {
    if is_nether(at) || is_end(at) { None } else { terrain.nearest_ruin(at) }
}

/// Where someone can stand at or above `p`: two metres of open air in a row.
fn stand_clear(terrain: &Terrain, p: Vec3) -> Vec3 {
    const ROOM: i32 = 8;
    let start = (p / CELL).floor().as_ivec3();
    let mut run = 0;
    for up in 0..2000 {
        if terrain.block(start + IVec3::Y * up).is_air() {
            run += 1;
            if run == ROOM {
                let first = up - (ROOM - 1);
                return if first == 0 { p } else { p.with_y((start.y + first) as f32 * CELL) };
            }
        } else {
            run = 0;
        }
    }
    p
}

/// Where to arrive at the End city nearest the player's x and z.
fn end_city_landing(w: &World) -> Option<Vec3> {
    let at = w.player.1.translation.xz();
    let cities = w.terrain.end().cities_near(at, 4000.0);
    cities.iter().map(|c| c.landing()).min_by(|a, b| a.xz().distance(at).total_cmp(&b.xz().distance(at)))
}

fn teleport(w: &mut World, to: Vec3) -> String {
    let to = stand_clear(&w.terrain, to);
    let (_, transform, _, entity) = &mut *w.player;
    // The player hovers there until the ground has loaded.
    player::teleport(&mut w.commands, *entity, transform, to);
    format!("Перемещение в {:.0} {:.0} {:.0}", to.x, to.y, to.z)
}

/// Sets every creature that is in reach and fits to die; how many there were.
fn kill(w: &mut World, which: impl Fn(&Mob) -> bool) -> usize {
    kill_all(w, which, KILL_RANGE)
}

fn kill_all(w: &mut World, which: impl Fn(&Mob) -> bool, range: f32) -> usize {
    let at = w.player.1.translation;
    let mut killed = 0;
    for (mut mob, transform) in &mut w.mobs {
        if mob.alive() && transform.translation.distance(at) <= range && which(&mob) {
            mob.health = 0.0;
            killed += 1;
        }
    }
    killed
}

/// Fills the metre-sized blocks between two points (one block for `setblock`).
fn fill(w: &mut World, a: Vec3, b: Vec3, name: &str) -> String {
    let material = match parse::find(&parse::blocks(), name) {
        Found::One(material) => material,
        Found::Many(names) => return format!("Неоднозначно: {}", trimmed(&names, 8)),
        Found::None => return format!("Нет материала «{name}»"),
    };
    let (a, b) = (parse::metre_block(a), parse::metre_block(b));
    let volume = parse::volume(a, b);
    let limit = if net::is_guest(&w.client) { MAX_GUEST_FILL } else { MAX_FILL };
    if volume > limit {
        return format!("Слишком много: {volume} м³, не больше {limit}");
    }
    let block = if material == Material::Air { Block::AIR } else { Block::solid(material) };
    w.terrain.set_blocks(parse::cells(a, b).map(|cell| (cell, block)));
    format!("Заполнено: {volume} м³")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_found_by_name_alias_and_prefix() {
        assert_eq!(canonical("GM"), "gamemode");
        assert_eq!(canonical("найти"), "locate");
        assert_eq!(canonical("nope"), "");
        assert!(usage("/tp 1 2 3").unwrap().starts_with("tp "));
        assert!(usage("difficu").unwrap().starts_with("difficulty"));
        // Several commands start with "g".
        assert_eq!(usage("g"), None);
        assert_eq!(usage(""), None);
    }
}
