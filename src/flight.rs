//! Elytra and the jet booster: opening the wings in a fall, gliding physics, the booster's
//! fuel and push, hurt from hitting walls, and the flames others see behind a boosting player.

use bevy::{light::NotShadowCaster, prelude::*};

use crate::{
    AppState, Creative,
    body::{Body, GRAVITY, MoveBodies},
    hud::Toast,
    items::{Inventory, Item, Stack},
    net::Avatar,
    player::Player,
    survival::Vitals,
};

/// Wear is counted in tenths of a second of gliding: seven minutes.
pub const ELYTRA_DURABILITY: u32 = 4200;
const WEAR_PER_SEC: f32 = 10.0;
/// Pushes a booster holds; each use burns one.
pub const BOOSTER_CHARGES: u32 = 32;
/// How long a push along the view lasts while gliding.
pub const BOOST_SECS: f32 = 1.5;
/// How long the flame shows after a hop.
const HOP_FLAME_SECS: f32 = 0.4;
/// The speed a boosting glider is pushed up to.
const BOOST_SPEED: f32 = 26.0;
/// Fastest a glider can go.
pub const MAX_GLIDE_SPEED: f32 = 60.0;
/// A hop off the ground: up, and forward.
const HOP_UP: f32 = 9.0;
const HOP_FORWARD: f32 = 5.0;
/// Speed lost in one frame by hitting something that hurts, and how much each point hurts.
const CRASH_SPEED: f32 = 6.0;
const CRASH_PER_SPEED: f32 = 0.5;
const FLAME_LIFE: f32 = 0.5;

pub struct FlightPlugin;

impl Plugin for FlightPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<UseBooster>()
            .init_resource::<Flight>()
            .add_systems(Startup, setup)
            .add_systems(Update, (wear_elytra, use_booster).chain().before(MoveBodies).run_if(in_state(AppState::Game)))
            .add_systems(
                Update,
                (track, crash, fly_flames, emit_flames).chain().after(MoveBodies).run_if(in_state(AppState::Game)),
            );
    }
}

/// The right button was pressed with a booster in hand.
#[derive(Message)]
pub struct UseBooster;

/// What the player's own flight looks like to others (see `Look`).
#[derive(Resource, Default, Clone, Copy)]
pub struct Flight {
    pub gliding: bool,
    pub boosting: bool,
}

/// One step of gliding for `dt` seconds. `dir` is the unit view direction. Minecraft's
/// model: the wings turn height into speed in a dive, speed into height when pulled up, and
/// a slow glider falls steeply.
pub fn glide(mut v: Vec3, dir: Vec3, dt: f32) -> Vec3 {
    // Minecraft's constants are per tick of 1/20 s.
    let k = dt * 20.0;
    let pitch = dir.y.clamp(-1.0, 1.0).asin();
    let level = Vec2::new(dir.x, dir.z);
    let level_len = level.length();
    let speed = Vec2::new(v.x, v.z).length();
    let lift = pitch.cos() * pitch.cos();
    v.y += GRAVITY * dt * (-1.0 + lift * 0.75);
    if v.y < 0.0 && level_len > 1e-4 {
        let d = v.y * -0.1 * lift * k;
        v += Vec3::new(level.x * d / level_len, d, level.y * d / level_len);
    }
    if pitch > 0.0 && level_len > 1e-4 {
        // Pulling up: speed turns into height.
        let d = speed * pitch.sin() * 0.04 * k;
        v += Vec3::new(-level.x * d / level_len, d * 3.2, -level.y * d / level_len);
    }
    if level_len > 1e-4 {
        let steer = (0.1 * k).min(1.0);
        v.x += (level.x / level_len * speed - v.x) * steer;
        v.z += (level.y / level_len * speed - v.z) * steer;
    }
    v *= Vec3::new(0.99, 0.98, 0.99).powf(k);
    v.clamp_length_max(MAX_GLIDE_SPEED)
}

/// A booster's push along the view while gliding.
pub fn boost_push(v: Vec3, dir: Vec3, dt: f32) -> Vec3 {
    let blend = 1.0 - 0.5f32.powf(dt * 20.0);
    (v + (dir * BOOST_SPEED - v) * blend).clamp_length_max(MAX_GLIDE_SPEED)
}

/// The view direction for the given yaw and pitch.
pub fn view_dir(yaw: f32, pitch: f32) -> Vec3 {
    Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch) * Vec3::NEG_Z
}

/// Whether the back slot holds elytra that aren't worn out.
pub fn can_glide(inventory: &Inventory) -> bool {
    inventory.back.is_some_and(|s| s.item == Item::Elytra && s.wear + 1 < ELYTRA_DURABILITY)
}

/// Charges of fuel in one piece of `item`.
pub fn fuel_charges(item: Item) -> Option<u32> {
    match item {
        Item::Coal | Item::Charcoal => Some(4),
        Item::Wood => Some(2),
        Item::Planks => Some(1),
        _ => None,
    }
}

/// Pours fuel from `hand` into the booster until it is full or the fuel is gone. Returns the
/// charges added.
pub fn refuel(booster: &mut Stack, hand: &mut Option<Stack>) -> u32 {
    let Some(per_piece) = hand.and_then(|h| fuel_charges(h.item)).filter(|_| booster.item == Item::JetBooster) else {
        return 0;
    };
    let mut added = 0;
    while booster.wear > 0
        && let Some(fuel) = hand
    {
        let n = per_piece.min(booster.wear);
        booster.wear -= n;
        added += n;
        fuel.count -= 1;
        if fuel.count == 0 {
            *hand = None;
        }
    }
    added
}

/// A click with `hand` on a slot: if it is fuel on a booster, the booster takes it (a full one
/// still takes the click). Whether the click was handled.
pub fn refuel_click(slot: &mut Option<Stack>, hand: &mut Option<Stack>) -> bool {
    let (Some(booster), Some(fuel)) = (slot.as_mut(), *hand) else { return false };
    if booster.item != Item::JetBooster || fuel_charges(fuel.item).is_none() {
        return false;
    }
    refuel(booster, hand);
    true
}

/// What the tooltip says about an elytra or booster.
pub fn wear_text(stack: &Stack) -> Option<String> {
    let left = stack.item.durability()?.saturating_sub(stack.wear);
    match stack.item {
        Item::Elytra => {
            let secs = (left as f32 / WEAR_PER_SEC) as u32;
            Some(format!("осталось полёта {}:{:02}", secs / 60, secs % 60))
        }
        Item::JetBooster => Some(format!("топливо {left}/{BOOSTER_CHARGES}")),
        _ => None,
    }
}

/// Gliding wears the wings; worn out or taken off, they close.
fn wear_elytra(
    time: Res<Time>,
    creative: Res<Creative>,
    mut inventory: ResMut<Inventory>,
    mut toast: ResMut<Toast>,
    mut body: Single<&mut Body, With<Player>>,
    mut spent: Local<f32>,
) {
    if !body.gliding {
        *spent = 0.0;
        return;
    }
    if !can_glide(&inventory) {
        body.gliding = false;
        return;
    }
    if creative.0 {
        return;
    }
    *spent += time.delta_secs() * WEAR_PER_SEC;
    let whole = *spent as u32;
    *spent -= whole as f32;
    if let Some(wings) = &mut inventory.back {
        wings.wear += whole;
        if wings.wear + 1 >= ELYTRA_DURABILITY {
            body.gliding = false;
            toast.show("Элитры износились".into());
        }
    }
}

fn use_booster(
    mut uses: MessageReader<UseBooster>,
    creative: Res<Creative>,
    mut inventory: ResMut<Inventory>,
    mut toast: ResMut<Toast>,
    player: Single<(&mut Body, &Player)>,
) {
    let (mut body, player) = player.into_inner();
    for _ in uses.read() {
        let selected = inventory.selected;
        let Some(booster) = inventory.slots[selected].as_mut().filter(|s| s.item == Item::JetBooster) else {
            continue;
        };
        if body.flying || body.in_water {
            continue;
        }
        if !creative.0 && booster.wear >= BOOSTER_CHARGES {
            toast.show(
                "Ускорителю нужно топливо: уголь, дерево или доски (в инвентаре кликните ими по ускорителю)".into(),
            );
            continue;
        }
        if !creative.0 {
            booster.wear += 1;
        }
        if body.gliding {
            body.boost = BOOST_SECS;
        } else {
            let forward = Quat::from_rotation_y(player.yaw) * Vec3::NEG_Z;
            let horizontal = body.velocity.with_y(0.0) + forward * HOP_FORWARD;
            body.velocity = horizontal.with_y(HOP_UP);
            body.ground_normal = None;
            body.boost = HOP_FLAME_SECS;
        }
    }
}

/// Shows others whether the player is gliding or boosting.
fn track(mut flight: ResMut<Flight>, body: Query<&Body, With<Player>>) {
    let body = body.single().ok();
    flight.gliding = body.is_some_and(|b| b.gliding);
    flight.boosting = body.is_some_and(|b| b.boost > 0.0);
}

/// Hitting something hard while gliding hurts, as in Minecraft: by the speed lost.
fn crash(
    creative: Res<Creative>,
    mut vitals: ResMut<Vitals>,
    mut toast: ResMut<Toast>,
    mut body: Single<&mut Body, With<Player>>,
) {
    let lost = std::mem::take(&mut body.crash);
    if lost > CRASH_SPEED && !creative.0 {
        vitals.damage(lost * CRASH_PER_SPEED - CRASH_SPEED * CRASH_PER_SPEED);
        toast.show("Вы врезались на лету".into());
    }
}

#[derive(Resource)]
struct FlameAssets {
    mesh: Handle<Mesh>,
    materials: [Handle<StandardMaterial>; 2],
}

fn setup(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let glow = |color: Color| StandardMaterial {
        base_color: color,
        emissive: color.to_linear() * 6.0,
        unlit: true,
        ..default()
    };
    commands.insert_resource(FlameAssets {
        mesh: meshes.add(Sphere::new(0.5)),
        materials: [materials.add(glow(Color::srgb(1.0, 0.55, 0.1))), materials.add(glow(Color::srgb(1.0, 0.9, 0.4)))],
    });
}

#[derive(Component)]
struct Flame {
    velocity: Vec3,
    age: f32,
    size: f32,
}

/// Sparks streaming out behind other players who are boosting.
fn emit_flames(
    mut commands: Commands,
    assets: Res<FlameAssets>,
    avatars: Query<(&Avatar, &Transform)>,
    me: Res<crate::net::Me>,
    mut seed: Local<u32>,
) {
    for (avatar, transform) in &avatars {
        if !avatar.look.boosting || avatar.token == me.0 {
            continue;
        }
        let back = transform.rotation * Vec3::Z;
        for i in 0..3 {
            *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let r = |shift: u32| ((*seed >> shift) & 0xff) as f32 / 255.0 - 0.5;
            let height = if avatar.look.gliding { 0.9 } else { 0.7 };
            commands.spawn((
                DespawnOnExit(AppState::Game),
                Flame {
                    velocity: back * 4.0 + Vec3::new(r(0), r(8), r(16)) * 1.5 - Vec3::Y * 1.0,
                    age: 0.0,
                    size: 0.14,
                },
                Mesh3d(assets.mesh.clone()),
                MeshMaterial3d(assets.materials[i % 2].clone()),
                NotShadowCaster,
                Transform::from_translation(
                    transform.translation + Vec3::Y * height + back * 0.3 + Vec3::new(r(4), r(12), r(20)) * 0.2,
                )
                .with_scale(Vec3::splat(0.14)),
            ));
        }
    }
}

fn fly_flames(mut commands: Commands, time: Res<Time>, mut flames: Query<(Entity, &mut Flame, &mut Transform)>) {
    let dt = time.delta_secs();
    for (entity, mut flame, mut transform) in &mut flames {
        flame.age += dt;
        if flame.age > FLAME_LIFE {
            commands.entity(entity).despawn();
            continue;
        }
        transform.translation += flame.velocity * dt;
        transform.scale = Vec3::splat(flame.size * (1.0 - flame.age / FLAME_LIFE));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Glides for `secs` from `start` along a fixed view; returns the final velocity.
    fn simulate(start: Vec3, dir: Vec3, secs: f32) -> Vec3 {
        let dt = 1.0 / 60.0;
        let mut v = start;
        for _ in 0..(secs / dt) as usize {
            v = glide(v, dir.normalize(), dt);
        }
        v
    }

    #[test]
    fn diving_speeds_up() {
        let v = simulate(Vec3::new(0.0, 0.0, -8.0), Vec3::new(0.0, -0.8, -0.6), 4.0);
        assert!(v.length() > 20.0, "dive reached only {}", v.length());
    }

    #[test]
    fn pulling_up_trades_speed_for_height() {
        let fast = Vec3::new(0.0, -2.0, -30.0);
        let up = simulate(fast, Vec3::new(0.0, 0.7, -0.7), 2.0);
        assert!(up.with_y(0.0).length() < 20.0, "kept {}", up.with_y(0.0).length());
        // And it climbed for a while on the way.
        let climb = simulate(fast, Vec3::new(0.0, 0.7, -0.7), 0.5);
        assert!(climb.y > 0.0);
    }

    #[test]
    fn speed_is_capped() {
        let v = simulate(Vec3::new(0.0, -50.0, 0.0), Vec3::new(0.0, -0.99, -0.14), 30.0);
        assert!(v.length() <= MAX_GLIDE_SPEED + 1e-3);
        let boosted = (0..600).fold(Vec3::ZERO, |v, _| boost_push(v, Vec3::NEG_Z, 1.0 / 60.0));
        assert!(boosted.length() <= MAX_GLIDE_SPEED);
        assert!(boosted.length() > BOOST_SPEED * 0.9);
    }

    #[test]
    fn slow_gliders_stall_into_a_steep_fall() {
        // Falls faster than it moves forward, until the dive builds speed back up.
        let v = simulate(Vec3::new(0.0, 0.0, -1.0), Vec3::new(0.0, 0.85, -0.5), 0.8);
        assert!(v.y < -6.0 && -v.y > v.with_y(0.0).length(), "{v}");
        // Looking straight up gives no lift at all.
        let up = simulate(Vec3::new(0.0, 0.0, -1.0), Vec3::Y, 1.0);
        assert!(up.y < -10.0, "{up}");
    }

    #[test]
    fn steering_has_little_lag_but_keeps_speed() {
        let v = simulate(Vec3::new(0.0, -3.0, -20.0), Vec3::new(1.0, 0.0, 0.0), 0.5);
        assert!(v.x > 10.0, "{v}");
    }

    #[test]
    fn fuel_goes_in_and_is_used_up() {
        let mut booster = Stack { wear: 10, ..Stack::new(Item::JetBooster, 1) };
        let mut hand = Some(Stack::new(Item::Coal, 5));
        assert_eq!(refuel(&mut booster, &mut hand), 10);
        // 4 + 4 + the first 2 of a third piece: three pieces are gone, two are left.
        assert_eq!((booster.wear, hand.map(|h| h.count)), (0, Some(2)));

        let mut booster = Stack { wear: 31, ..Stack::new(Item::JetBooster, 1) };
        let mut planks = Some(Stack::new(Item::Planks, 1));
        assert_eq!(refuel(&mut booster, &mut planks), 1);
        assert_eq!((booster.wear, planks), (30, None));

        let mut wood = Some(Stack::new(Item::Wood, 3));
        let mut empty = Stack { wear: BOOSTER_CHARGES, ..Stack::new(Item::JetBooster, 1) };
        refuel(&mut empty, &mut wood);
        assert_eq!((empty.wear, wood.map(|h| h.count)), (BOOSTER_CHARGES - 6, None));

        let mut dirt = Some(Stack::new(Item::Dirt, 3));
        assert_eq!(refuel(&mut empty, &mut dirt), 0);
        assert_eq!(dirt.map(|h| h.count), Some(3));
    }

    #[test]
    fn clicking_fuel_on_a_booster_is_handled() {
        let mut slot = Some(Stack { wear: 8, ..Stack::new(Item::JetBooster, 1) });
        let mut hand = Some(Stack::new(Item::Charcoal, 1));
        assert!(refuel_click(&mut slot, &mut hand));
        assert_eq!((slot.unwrap().wear, hand), (4, None));
        // A full booster swallows the click and keeps the fuel in hand.
        let mut full = Some(Stack::new(Item::JetBooster, 1));
        let mut hand = Some(Stack::new(Item::Coal, 2));
        assert!(refuel_click(&mut full, &mut hand));
        assert_eq!(hand.map(|h| h.count), Some(2));
        // Other items aren't fuel for it, and other stacks aren't boosters.
        let mut hand = Some(Stack::new(Item::Dirt, 1));
        assert!(!refuel_click(&mut full, &mut hand));
        let mut dirt = Some(Stack::new(Item::Dirt, 1));
        let mut hand = Some(Stack::new(Item::Coal, 1));
        assert!(!refuel_click(&mut dirt, &mut hand));
    }

    #[test]
    fn worn_out_elytra_do_not_glide() {
        let mut inventory = Inventory::default();
        assert!(!can_glide(&inventory));
        inventory.back = Some(Stack::new(Item::Elytra, 1));
        assert!(can_glide(&inventory));
        inventory.back = Some(Stack { wear: ELYTRA_DURABILITY - 1, ..Stack::new(Item::Elytra, 1) });
        assert!(!can_glide(&inventory));
    }
}
