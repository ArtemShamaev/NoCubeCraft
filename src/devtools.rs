//! Debug builds only: open a world straight from the environment, stand somewhere, take a
//! screenshot once the terrain has settled, and quit. For looking at the game without
//! clicking through menus:
//!
//! `NOCUBECRAFT_OPEN=<world> NOCUBECRAFT_SEED=<seed> NOCUBECRAFT_AT="x y z yaw pitch"
//!  NOCUBECRAFT_TIME=0.25 NOCUBECRAFT_SHOT=shot.png cargo run`
//!
//! `NOCUBECRAFT_PORTAL=1` also builds a lit portal around the player, to go through it, and
//! `NOCUBECRAFT_SUMMON="ghast creeper"` puts creatures in a row in front of them.

use bevy::{
    prelude::*,
    render::view::screenshot::{Screenshot, save_to_disk},
};

use crate::{
    AppState, MenuPage,
    body::Body,
    mobs::{MobKind, Summon},
    player::Player,
    portals::{self, Light},
    sky::TimeOfDay,
    terrain::Terrain,
    worlds,
};

pub struct DevtoolsPlugin;

impl Plugin for DevtoolsPlugin {
    fn build(&self, app: &mut App) {
        if std::env::var_os("NOCUBECRAFT_OPEN").is_none() {
            return;
        }
        app.add_systems(OnEnter(MenuPage::Main), open)
            .add_systems(Update, (place, shoot).chain().run_if(in_state(AppState::Game)));
    }
}

fn var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

fn open(mut commands: Commands, mut state: ResMut<NextState<AppState>>, mut done: Local<bool>) {
    if std::mem::replace(&mut *done, true) {
        return;
    }
    let name = var("NOCUBECRAFT_OPEN").unwrap_or_default();
    let world = match worlds::list().into_iter().find(|w| w.info.name == name) {
        Some(world) => world,
        None => worlds::create(&name, &var("NOCUBECRAFT_SEED").unwrap_or_default(), true).expect("a new world"),
    };
    commands.insert_resource(world);
    state.set(AppState::Game);
}

/// Puts the player where asked, once.
fn place(
    mut player: Query<(&mut Player, &mut Transform, &mut Body)>,
    time_of_day: Option<ResMut<TimeOfDay>>,
    mut terrain: ResMut<Terrain>,
    mut lights: MessageWriter<Light>,
    mut summons: MessageWriter<Summon>,
    mut done: Local<bool>,
) {
    let Ok((mut player, mut transform, mut body)) = player.single_mut() else { return };
    if std::mem::replace(&mut *done, true) {
        return;
    }
    // Hover where put (new worlds here are creative).
    body.flying = true;
    if let Some(at) = var("NOCUBECRAFT_AT") {
        let n: Vec<f32> = at.split_whitespace().filter_map(|v| v.parse().ok()).collect();
        if n.len() >= 3 {
            transform.translation = Vec3::new(n[0], n[1], n[2]);
        }
        if n.len() >= 5 {
            player.yaw = n[3].to_radians();
            player.pitch = n[4].to_radians();
        }
    }
    if let (Some(t), Some(mut time_of_day)) = (var("NOCUBECRAFT_TIME").and_then(|t| t.parse().ok()), time_of_day) {
        time_of_day.0 = t;
    }
    let names = var("NOCUBECRAFT_SUMMON").unwrap_or_default();
    let ahead = Quat::from_rotation_y(player.yaw) * Vec3::NEG_Z;
    let side = ahead.cross(Vec3::Y);
    for (i, kind) in names.split_whitespace().filter_map(MobKind::named).enumerate() {
        let at = transform.translation + ahead * 4.0 + side * (i as f32 * 1.6 - 1.6);
        summons.write(Summon { kind, at, yaw: player.yaw + std::f32::consts::PI });
    }
    if var("NOCUBECRAFT_PORTAL").is_some() {
        let base =
            transform.translation.with_y(terrain.surface_height(transform.translation.x, transform.translation.z));
        let portal = portals::build(&mut terrain, base);
        lights.write(Light(portal));
        transform.translation = portal.center() - Vec3::Y * 0.8;
        body.flying = false;
    }
}

/// Once no chunk has been building for a few seconds, takes the picture and quits.
fn shoot(
    mut commands: Commands,
    time: Res<Time<Real>>,
    terrain: Res<Terrain>,
    player: Query<(), (With<Player>, With<Body>)>,
    mut quiet: Local<f32>,
    mut shot: Local<Option<f32>>,
    mut exit: MessageWriter<AppExit>,
) {
    if let Some(since) = &mut *shot {
        *since += time.delta_secs();
        if *since > 2.0 {
            exit.write(AppExit::Success);
        }
        return;
    }
    let (_, building, _) = terrain.chunk_counts();
    *quiet = if building == 0 && !player.is_empty() { *quiet + time.delta_secs() } else { 0.0 };
    if *quiet < 4.0 {
        return;
    }
    let path = var("NOCUBECRAFT_SHOT").unwrap_or_else(|| "shot.png".into());
    commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
    *shot = Some(0.0);
}
