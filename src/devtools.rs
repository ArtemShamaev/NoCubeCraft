//! Debug builds only: open a world straight from the environment, stand somewhere, take a
//! screenshot once the terrain has settled, and quit. For looking at the game without
//! clicking through menus. No window opens: everything renders into a 1280×800 image.
//!
//! `NOCUBECRAFT_OPEN=<world> NOCUBECRAFT_SEED=<seed> NOCUBECRAFT_AT="x y z yaw pitch"
//!  NOCUBECRAFT_TIME=0.25 NOCUBECRAFT_SHOT=shot.png cargo run`
//!
//! `NOCUBECRAFT_SETTLE=<seconds>` is how long they get before the shot (default 4).
//! `NOCUBECRAFT_LAND=<metres>` puts the player that high over the ground at x and z.
//! `NOCUBECRAFT_PORTAL=1` also builds a lit portal around the player, to go through it, and
//! `NOCUBECRAFT_SUMMON="ghast creeper"` puts creatures in a row in front of them.
//! `NOCUBECRAFT_STAND=1` lets the player drop onto the ground once it has loaded (otherwise they hover),
//! `NOCUBECRAFT_SURVIVAL=1` plays in survival (creatures notice the player), and
//! `NOCUBECRAFT_LEVITATE=1` makes them float upwards, as if hit by a shulker's bullet.
//! `NOCUBECRAFT_GLIDE=1` puts elytra and a booster on the player and sets them gliding along the
//! view (with `NOCUBECRAFT_BOOST=1` the booster burns too), and `NOCUBECRAFT_AVATAR="glide boost"`
//! shows another player ahead, wearing elytra (`glide` spreads them, `boost` lights the flame).
//! `NOCUBECRAFT_LIGHT=1` hangs a torch's light at the camera (for caves).
//! `NOCUBECRAFT_COMMANDS="fill ~ ~ ~ ~3 ~3 ~3 stone; tp ~ ~10 ~"` runs console commands.

use bevy::{
    camera::RenderTarget,
    prelude::*,
    render::{
        render_resource::TextureFormat,
        view::screenshot::{Screenshot, save_to_disk},
    },
};

use crate::{
    AppState, Creative, MenuPage,
    body::Body,
    items::{Inventory, Item},
    mobs::{MobKind, Summon},
    net::{Avatar, Look},
    player::Player,
    portals::{self, Light},
    sky::TimeOfDay,
    terrain::Terrain,
    worlds,
};

/// What every camera draws into instead of a window.
#[derive(Resource)]
struct Canvas(Handle<Image>);

pub struct DevtoolsPlugin;

impl Plugin for DevtoolsPlugin {
    fn build(&self, app: &mut App) {
        if std::env::var_os("NOCUBECRAFT_OPEN").is_none() {
            return;
        }
        let image = Image::new_target_texture(1280, 800, TextureFormat::Rgba8UnormSrgb, None);
        let canvas = app.world_mut().resource_mut::<Assets<Image>>().add(image);
        app.insert_resource(Canvas(canvas))
            .add_observer(|add: On<Add<Camera>>, mut commands: Commands, canvas: Res<Canvas>| {
                commands.entity(add.entity).insert(RenderTarget::Image(canvas.0.clone().into()));
            })
            .add_systems(OnEnter(MenuPage::Main), open)
            .add_systems(Update, (place, release, shoot).chain().run_if(in_state(AppState::Game)));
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

/// With `NOCUBECRAFT_STAND`, ends the hovering once the ground under the player can be stood on.
fn release(
    terrain: Res<Terrain>,
    mut player: Query<(&Transform, &mut Body), With<Player>>,
) {
    let Ok((transform, mut body)) = player.single_mut() else { return };
    if var("NOCUBECRAFT_STAND").is_some() && body.flying && terrain.is_ready_around(transform.translation) {
        body.flying = false;
    }
}

/// Puts the player where asked, once.
fn place(
    mut player: Query<(&mut Player, &mut Transform, &mut Body)>,
    time_of_day: Option<ResMut<TimeOfDay>>,
    mut terrain: ResMut<Terrain>,
    mut lights: MessageWriter<Light>,
    mut commands: Commands,
    inventory: Option<ResMut<Inventory>>,
    mut creative: ResMut<Creative>,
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
            // `NOCUBECRAFT_LAND=2` stands that high over the ground instead of at `y`.
            if let Some(dy) = var("NOCUBECRAFT_LAND").and_then(|v| v.parse::<f32>().ok()) {
                transform.translation.y = terrain.surface_height(n[0], n[2]) + dy;
            }
        }
        if n.len() >= 5 {
            player.yaw = n[3].to_radians();
            player.pitch = n[4].to_radians();
        }
    }
    // A torch-like light at the camera, for looking into caves and dungeons.
    if var("NOCUBECRAFT_LIGHT").is_some() {
        commands.spawn((crate::props::torch_light(), Transform::from_translation(transform.translation + Vec3::Y * 0.5)));
    }
    if let (Some(t), Some(mut time_of_day)) = (var("NOCUBECRAFT_TIME").and_then(|t| t.parse().ok()), time_of_day) {
        time_of_day.0 = t;
    }
    let view = crate::flight::view_dir(player.yaw, player.pitch);
    if var("NOCUBECRAFT_GLIDE").is_some()
        && let Some(mut inventory) = inventory
    {
        inventory.back = Some(crate::items::Stack::new(Item::Elytra, 1));
        inventory.add(Item::JetBooster, 1);
        body.flying = false;
        body.gliding = true;
        body.glide_dir = view;
        body.velocity = view * 20.0;
        if var("NOCUBECRAFT_BOOST").is_some() {
            body.boost = 1e6;
        }
    }
    if let Some(flags) = var("NOCUBECRAFT_AVATAR") {
        let has = |name: &str| flags.split_whitespace().any(|f| f == name);
        let look = Look { elytra: true, gliding: has("glide"), boosting: has("boost"), ..default() };
        let at = transform.translation + view.with_y(0.0).normalize_or_zero() * 6.0;
        commands.spawn((
            DespawnOnExit(AppState::Game),
            Avatar { name: "Тест".into(), token: 99, look },
            Transform::from_translation(at).with_rotation(Quat::from_rotation_y(player.yaw + 0.6)),
        ));
    }
    if var("NOCUBECRAFT_SURVIVAL").is_some() {
        creative.0 = false;
    }
    if var("NOCUBECRAFT_LEVITATE").is_some() {
        body.levitate = 60.0;
    }
    if var("NOCUBECRAFT_PORTAL").is_some() {
        let base =
            transform.translation.with_y(terrain.surface_height(transform.translation.x, transform.translation.z));
        let portal = portals::build(&mut terrain, base);
        lights.write(Light(portal));
        transform.translation = portal.center() - Vec3::Y * 0.8;
        body.flying = false;
    }
    for line in var("NOCUBECRAFT_COMMANDS").unwrap_or_default().split(';').filter(|l| !l.trim().is_empty()) {
        commands.run_system_cached_with(crate::console::run, line.to_string());
    }
}

/// Puts the creatures in a row in front of the player.
fn summon(summons: &mut MessageWriter<Summon>, player: &Player, at: Vec3) {
    let names = var("NOCUBECRAFT_SUMMON").unwrap_or_default();
    let ahead = Quat::from_rotation_y(player.yaw) * Vec3::NEG_Z;
    let side = ahead.cross(Vec3::Y);
    for (i, kind) in names.split_whitespace().filter_map(MobKind::named).enumerate() {
        let at = at + ahead * 4.0 + side * (i as f32 * 1.6 - 1.6);
        summons.write(Summon { kind, at, yaw: player.yaw + std::f32::consts::PI });
    }
}

/// Once no chunk has been building for a few seconds, takes the picture and quits.
fn shoot(
    mut commands: Commands,
    canvas: Res<Canvas>,
    time: Res<Time<Real>>,
    terrain: Res<Terrain>,
    player: Query<(&Player, &Transform), With<Body>>,
    mut summons: MessageWriter<Summon>,
    mut summoned: Local<bool>,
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
    // Creatures only come once the ground under them exists, and get a few seconds to settle.
    if let Ok((player, transform)) = player.single()
        && !std::mem::replace(&mut *summoned, true)
    {
        summon(&mut summons, player, transform.translation);
        let settle: f32 = var("NOCUBECRAFT_SETTLE").and_then(|v| v.parse().ok()).unwrap_or(4.0);
        *quiet = 4.0 - settle;
        return;
    }
    let path = var("NOCUBECRAFT_SHOT").unwrap_or_else(|| "shot.png".into());
    commands.spawn(Screenshot::image(canvas.0.clone())).observe(save_to_disk(path));
    *shot = Some(0.0);
}
