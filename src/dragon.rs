//! The ender dragon: circles the pillars, swoops at players, and now and then perches on the
//! fountain. End crystals on the pillars heal it through a beam and blow up when hit. Its health
//! shows at the top of the screen. When it dies the exit portal lights, an egg is left and the
//! gateway opens (see `end`).

use std::{collections::HashMap, f32::consts::FRAC_PI_2};

use avian3d::prelude::*;
use bevy::{light::NotShadowCaster, prelude::*};
use bevy_replicon::prelude::*;

use crate::{
    AppState, Creative,
    body::{Body, MoveBodies},
    drops::Drop,
    end::EndProgress,
    explosions::Explode,
    items::{Item, PropKind, Stack},
    mobs::{Mob, MobKind, Shaped, spawn_mob},
    net::{AvatarOf, Notice},
    player::Player,
    props::{self, Prop},
    save::LoadWorld,
    sound::{PlaySound, Sfx},
    survival::{Hurt, Vitals},
    terrain::{EGG_AT, END_SURFACE, PERCH, is_end, pillars},
};

const ORBIT_RADIUS: f32 = 48.0;
const ORBIT_HEIGHT: f32 = END_SURFACE + 34.0;
const CIRCLE_SPEED: f32 = 13.0;
const CHARGE_SPEED: f32 = 26.0;
/// Health a crystal in its beam gives back per second.
const HEAL: f32 = 2.0;
/// What the dragon loses when the crystal healing it blows up.
const CRYSTAL_BACKLASH: f32 = 10.0;
const CRYSTAL_BLAST: f32 = 4.0;
const PERCH_SECS: f32 = 10.0;
/// Seconds without a player in the End before the dragon is put away.
const ABSENT_SECS: f32 = 10.0;

pub struct DragonPlugin;

impl Plugin for DragonPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Crystals>()
            .add_systems(OnEnter(AppState::Game), spawn_ui.after(LoadWorld))
            .add_systems(OnExit(AppState::Game), |mut c: ResMut<Crystals>| *c = Crystals::default())
            .add_systems(Update, (armor, show_bar, flap, show_beam).run_if(in_state(AppState::Game)))
            .add_systems(Update, (tend, crystals).chain().run_if(in_state(AppState::Game)).run_if(crate::net::authority))
            .add_systems(
                Update,
                (fly, finale).chain().after(MoveBodies).run_if(in_state(AppState::Game)).run_if(crate::net::authority),
            );
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Circle,
    Charge,
    Land,
    Perch,
}

/// The dragon's own movement; it ignores the body physics that carry other creatures.
#[derive(Component)]
struct Flight {
    phase: Phase,
    /// Seconds in this phase.
    t: f32,
    pos: Vec3,
    vel: Vec3,
    angle: f32,
    next_charge: f32,
    next_perch: f32,
    struck: bool,
    pulse: f32,
}

impl Flight {
    fn at(pos: Vec3) -> Self {
        Self {
            phase: Phase::Circle,
            t: 0.0,
            pos,
            vel: Vec3::ZERO,
            angle: pos.z.atan2(pos.x),
            next_charge: 6.0,
            next_perch: 40.0,
            struck: false,
            pulse: 0.0,
        }
    }
}

fn orbit(angle: f32) -> Vec3 {
    Vec3::new(angle.cos() * ORBIT_RADIUS + 0.5, ORBIT_HEIGHT + 5.0 * (angle * 3.0).sin(), angle.sin() * ORBIT_RADIUS + 0.5)
}

/// Crystals seen last time, so that a vanished one is known to have blown, and the one whose
/// beam reaches the dragon.
#[derive(Resource, Default)]
struct Crystals {
    known: HashMap<Entity, Vec3>,
    beamed: Option<Entity>,
}

fn nearest_crystal(from: Vec3, crystals: impl Iterator<Item = (Entity, Vec3)>) -> Option<(Entity, Vec3)> {
    crystals.min_by(|a, b| a.1.distance(from).total_cmp(&b.1.distance(from)))
}

/// A hitbox as big as the dragon: body, head and wings.
fn armor(mut commands: Commands, mobs: Query<(Entity, &Mob), Added<Mob>>) {
    for (entity, mob) in &mobs {
        if mob.kind == MobKind::EnderDragon {
            commands.entity(entity).insert(Collider::compound(vec![
                (Vec3::new(0.0, 1.3, 0.2), Quat::IDENTITY, Collider::cuboid(1.8, 1.6, 7.0)),
                (Vec3::new(0.0, 1.6, -2.7), Quat::IDENTITY, Collider::cuboid(1.2, 1.0, 1.6)),
                (Vec3::new(0.0, 1.7, 0.2), Quat::IDENTITY, Collider::cuboid(12.0, 0.8, 2.6)),
            ]));
        }
    }
}

/// Puts the dragon and the crystals into the End once someone is there, and the dragon away
/// when they have all left. A dragon that was hurt comes back as hurt.
fn tend(
    mut commands: Commands,
    time: Res<Time>,
    mut end: ResMut<EndProgress>,
    players: Query<&Transform, Or<(With<Player>, With<AvatarOf>)>>,
    dragons: Query<(Entity, &Mob)>,
    mut absent: Local<f32>,
) {
    let anyone = players.iter().any(|t| is_end(t.translation));
    if anyone && !end.crystals_placed {
        end.crystals_placed = true;
        for pillar in pillars() {
            props::spawn(&mut commands, PropKind::EndCrystal, Transform::from_translation(pillar.crystal()), 0.0);
        }
    }
    if end.slain {
        return;
    }
    let dragon = dragons.iter().find(|(_, m)| m.kind == MobKind::EnderDragon);
    match dragon {
        None if anyone => {
            let mut mob = Mob::new(MobKind::EnderDragon);
            mob.health = end.dragon_health.unwrap_or(mob.health);
            spawn_mob(&mut commands, mob, Vec3::new(0.5, ORBIT_HEIGHT, 40.0), 0.0);
        }
        Some((entity, mob)) => {
            if mob.alive() {
                end.dragon_health = Some(mob.health);
            }
            *absent = if anyone { 0.0 } else { *absent + time.delta_secs() };
            if *absent > ABSENT_SECS {
                commands.entity(entity).despawn();
            }
        }
        None => {}
    }
}

/// Crystals that vanish explode; the dragon is healed by the nearest one and hurt when it goes.
fn crystals(
    time: Res<Time>,
    mut seen: ResMut<Crystals>,
    props: Query<(Entity, &Prop, &Transform)>,
    mut dragons: Query<(&mut Mob, &Transform), Without<Prop>>,
    mut explode: MessageWriter<Explode>,
) {
    let now: HashMap<Entity, Vec3> = props
        .iter()
        .filter(|(_, p, _)| p.0 == PropKind::EndCrystal)
        .map(|(e, _, t)| (e, t.translation + Vec3::Y * 1.0))
        .collect();
    let mut dragon = dragons.iter_mut().find(|(m, _)| m.kind == MobKind::EnderDragon && m.alive());
    for (entity, at) in &seen.known {
        if now.contains_key(entity) {
            continue;
        }
        explode.write(Explode { at: *at, radius: CRYSTAL_BLAST });
        if seen.beamed == Some(*entity)
            && let Some((mob, _)) = &mut dragon
        {
            mob.health -= CRYSTAL_BACKLASH;
            mob.flash = 0.25;
        }
    }
    seen.known = now;
    seen.beamed = None;
    if let Some((mob, transform)) = &mut dragon
        && let Some((entity, _)) = nearest_crystal(transform.translation, seen.known.iter().map(|(e, p)| (*e, *p)))
    {
        seen.beamed = Some(entity);
        let max = MobKind::EnderDragon.species().health;
        mob.health = (mob.health + HEAL * time.delta_secs()).min(max);
    }
}

/// Moves the dragon along its own paths and strikes whoever it flies into.
fn fly(
    mut commands: Commands,
    time: Res<Time>,
    creative: Res<Creative>,
    mut vitals: ResMut<Vitals>,
    mut dragons: Query<(Entity, &mut Mob, &mut Body, &mut Transform, Option<&mut Flight>)>,
    mut host: Query<(&Transform, &mut Body), (With<Player>, Without<Mob>)>,
    guests: Query<(&Transform, &AvatarOf), (Without<Player>, Without<Mob>)>,
    mut hurts: MessageWriter<ToClients<Hurt>>,
    mut sounds: MessageWriter<PlaySound>,
) {
    let dt = time.delta_secs();
    let mut people: Vec<(Vec3, Option<ClientId>)> = guests.iter().map(|(t, a)| (t.translation, Some(a.0))).collect();
    people.extend(host.iter().map(|(t, _)| (t.translation, None)));
    // Who gets hurt, how badly, and thrown which way.
    let mut strikes: Vec<(Option<ClientId>, f32, Vec3)> = Vec::new();
    for (entity, mut mob, mut body, mut transform, flight) in &mut dragons {
        if mob.kind != MobKind::EnderDragon {
            continue;
        }
        let Some(mut f) = flight else {
            commands.entity(entity).insert(Flight::at(transform.translation));
            continue;
        };
        body.velocity = Vec3::ZERO;
        body.wish = Vec3::ZERO;
        body.jump = false;
        body.descend = false;
        mob.flash = (mob.flash - dt).max(0.0);
        if !mob.alive() {
            f.pos.y -= 2.0 * dt;
            transform.translation = f.pos;
            continue;
        }
        let species = mob.kind.species();
        let near = people
            .iter()
            .copied()
            .filter(|(p, _)| is_end(*p))
            .min_by(|a, b| a.0.distance(f.pos).total_cmp(&b.0.distance(f.pos)));
        f.t += dt;
        f.next_charge -= dt;
        f.next_perch -= dt;
        let desired = match f.phase {
            Phase::Circle => {
                f.angle += CIRCLE_SPEED / ORBIT_RADIUS * dt;
                if f.next_charge <= 0.0 && near.is_some_and(|(p, _)| p.distance(f.pos) < 110.0) {
                    f.phase = Phase::Charge;
                    f.t = 0.0;
                    f.struck = false;
                    f.next_charge = 11.0;
                    sounds.write(PlaySound::at(Sfx::Moan, f.pos));
                } else if f.next_perch <= 0.0 {
                    f.phase = Phase::Land;
                    f.t = 0.0;
                    f.next_perch = 45.0;
                }
                (orbit(f.angle + 0.35) - f.pos).normalize_or_zero() * CIRCLE_SPEED
            }
            Phase::Charge => {
                let target = near.map_or(orbit(f.angle), |(p, _)| p + Vec3::Y * 1.0);
                let to = target - f.pos;
                if !f.struck && near.is_some_and(|(p, _)| (p + Vec3::Y).distance(f.pos + Vec3::Y * 1.3) < 4.2) {
                    f.struck = true;
                    let (p, who) = near.expect("someone was near");
                    strikes.push((who, species.damage, (p - f.pos).with_y(0.0).normalize_or_zero() * 12.0 + Vec3::Y * 5.0));
                    sounds.write(PlaySound::at(Sfx::Hit, f.pos));
                }
                if f.t > 5.0 || (f.struck && f.t > 1.0) || (f.t > 1.0 && to.length() < 4.0) {
                    f.phase = Phase::Circle;
                    f.angle = f.pos.z.atan2(f.pos.x - 0.5);
                }
                to.normalize_or_zero() * CHARGE_SPEED
            }
            Phase::Land => {
                let to = PERCH - f.pos;
                if to.length() < 1.2 {
                    f.phase = Phase::Perch;
                    f.t = 0.0;
                    f.pulse = 1.5;
                }
                to.normalize_or_zero() * (to.length() * 1.2 + 3.0).min(CIRCLE_SPEED + 3.0)
            }
            Phase::Perch => {
                f.pulse -= dt;
                if f.pulse <= 0.0 {
                    f.pulse = 1.6;
                    for (p, who) in people.iter().filter(|(p, _)| p.distance(f.pos) < 8.0) {
                        strikes.push((*who, species.damage * 0.4, (*p - f.pos).with_y(0.0).normalize_or_zero() * 9.0 + Vec3::Y * 4.0));
                    }
                    sounds.write(PlaySound::at(Sfx::Moan, f.pos));
                }
                if f.t > PERCH_SECS {
                    f.phase = Phase::Circle;
                    f.angle = f.pos.z.atan2(f.pos.x - 0.5);
                    f.vel.y += 6.0;
                }
                (PERCH - f.pos) * 2.0
            }
        };
        f.vel = f.vel.lerp(desired, 1.0 - (-2.5 * dt).exp());
        let step = f.vel * dt;
        f.pos += step;
        f.pos.y = f.pos.y.max(END_SURFACE + 1.5);
        transform.translation = f.pos;
        let facing = if f.phase == Phase::Perch {
            near.map_or(f.vel, |(p, _)| p - f.pos).with_y(0.0)
        } else {
            f.vel
        };
        if facing.length() > 0.5 {
            let target = Transform::IDENTITY.looking_to(facing, Vec3::Y).rotation;
            transform.rotation = transform.rotation.slerp(target, 1.0 - (-3.0 * dt).exp());
        }
    }
    for (who, damage, push) in strikes {
        match who {
            Some(client) => {
                hurts.write(ToClients { targets: SendTargets::Single(client), message: Hurt { amount: damage, push } });
            }
            None => {
                if !creative.0 {
                    vitals.damage(damage);
                }
                if let Ok((_, mut body)) = host.single_mut() {
                    body.velocity += push;
                    body.ground_normal = None;
                }
            }
        }
    }
}

/// When the dragon dies: the world remembers, everyone is told, and the egg appears.
fn finale(
    mut end: ResMut<EndProgress>,
    dragons: Query<&Mob>,
    mut drops: MessageWriter<Drop>,
    mut notices: MessageWriter<ToClients<Notice>>,
) {
    if end.slain || !dragons.iter().any(|m| m.kind == MobKind::EnderDragon && !m.alive()) {
        return;
    }
    end.slain = true;
    end.dragon_health = None;
    notices.write(ToClients {
        targets: SendTargets::All,
        message: Notice("Дракон Края повержен! В фонтане открылся путь домой".into()),
    });
    if !end.egg_given {
        end.egg_given = true;
        drops.write(Drop { stack: Stack::new(Item::DragonEgg, 1), at: EGG_AT, velocity: Vec3::ZERO, delay: 0.0 });
    }
}

#[derive(Component)]
struct DragonBar;

#[derive(Component)]
struct Beam;

fn spawn_ui(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>) {
    let shadow = TextShadow { offset: Vec2::splat(1.5), color: Color::srgba(0.0, 0.0, 0.0, 0.6) };
    let bar = commands
        .spawn((
            DragonBar,
            DespawnOnExit(AppState::Game),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                top: px(14),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: px(4),
                ..default()
            },
            Visibility::Hidden,
            Pickable::IGNORE,
        ))
        .id();
    commands.spawn((
        Text::new("Дракон Края"),
        TextFont { font_size: FontSize::Px(18.0), ..default() },
        shadow,
        ChildOf(bar),
    ));
    commands
        .spawn((
            Node {
                width: px(420),
                height: px(12),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(4)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.55)),
            BorderColor::all(Color::srgba(1.0, 1.0, 1.0, 0.25)),
            ChildOf(bar),
        ))
        .with_child((
            Node { width: percent(100), height: percent(100), border_radius: BorderRadius::all(px(3)), ..default() },
            BackgroundColor(Color::srgb(0.65, 0.3, 0.95)),
        ));
    // The healing beam: one thin glowing rod, stretched between a crystal and the dragon.
    commands
        .spawn((Beam, DespawnOnExit(AppState::Game), Transform::default(), Visibility::Hidden))
        .with_child((
            Mesh3d(meshes.add(Cylinder::new(0.12, 1.0))),
            MeshMaterial3d(materials.add(StandardMaterial {
                base_color: Color::srgb(1.0, 0.5, 0.9),
                emissive: LinearRgba::rgb(10.0, 3.0, 8.0),
                unlit: true,
                ..default()
            })),
            Transform::from_rotation(Quat::from_rotation_x(FRAC_PI_2)),
            NotShadowCaster,
        ));
}

/// The boss bar, while a living dragon is about and the player is in its world.
fn show_bar(
    mobs: Query<&Mob>,
    player: Single<&Transform, With<Player>>,
    bar: Single<(&mut Visibility, &Children), With<DragonBar>>,
    children: Query<&Children>,
    mut fills: Query<&mut Node>,
) {
    let (mut visibility, parts) = bar.into_inner();
    let dragon = mobs.iter().find(|m| m.kind == MobKind::EnderDragon && m.alive());
    let shown = dragon.is_some() && is_end(player.translation);
    visibility.set_if_neq(if shown { Visibility::Inherited } else { Visibility::Hidden });
    let Some(mob) = dragon.filter(|_| shown) else { return };
    let fill = parts.get(1).and_then(|frame| children.get(*frame).ok()).and_then(|c| c.first().copied());
    if let Some(mut node) = fill.and_then(|f| fills.get_mut(f).ok()) {
        node.width = percent(100.0 * (mob.health / mob.kind.species().health).clamp(0.0, 1.0));
    }
}

/// Wings beat: the two wing blocks of the shape-built dragon swing about the shoulders.
fn flap(
    time: Res<Time>,
    dragons: Query<(&Mob, &Shaped, Option<&Flight>)>,
    parts: Query<&Children>,
    mut transforms: Query<&mut Transform>,
) {
    for (mob, shaped, flight) in &dragons {
        if mob.kind != MobKind::EnderDragon {
            continue;
        }
        let Ok(children) = parts.get(shaped.0) else { continue };
        let rate = if flight.is_some_and(|f| f.phase == Phase::Perch) { 1.2 } else { 3.5 };
        let a = 0.45 * (time.elapsed_secs() * rate).sin();
        for (side, index) in [(-1.0f32, 3), (1.0, 5)] {
            let Some(&wing) = children.get(index) else { continue };
            let Ok(mut t) = transforms.get_mut(wing) else { continue };
            let turn = Quat::from_rotation_z(side * a);
            let shoulder = Vec3::new(side * 1.0, 1.7, 0.2);
            t.translation = shoulder + turn * Vec3::new(side * 2.6, 0.0, 0.0);
            t.rotation = turn;
        }
    }
}

/// The beam from the crystal that is healing the dragon, on every screen.
fn show_beam(
    dragons: Query<(&Mob, &Transform)>,
    props: Query<(Entity, &Prop, &Transform), Without<Mob>>,
    mut beam: Single<(&mut Transform, &mut Visibility), (With<Beam>, Without<Mob>, Without<Prop>)>,
) {
    let (transform, visibility) = &mut *beam;
    let dragon = dragons.iter().find(|(m, _)| m.kind == MobKind::EnderDragon && m.alive());
    let to = dragon.and_then(|(_, t)| {
        let at = t.translation + Vec3::Y * 1.3;
        let crystals = props
            .iter()
            .filter(|(_, p, _)| p.0 == PropKind::EndCrystal)
            .map(|(e, _, t)| (e, t.translation + Vec3::Y * 1.1));
        nearest_crystal(at, crystals).map(|(_, crystal)| (crystal, at))
    });
    match to {
        Some((a, b)) if a.distance(b) > 0.5 => {
            let d = b - a;
            transform.translation = (a + b) / 2.0;
            transform.rotation = Transform::IDENTITY.looking_to(d, Vec3::Y).rotation;
            transform.scale = Vec3::new(1.0, 1.0, d.length());
            visibility.set_if_neq(Visibility::Inherited);
        }
        _ => {
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_orbit_circles_the_pillars_above_the_island() {
        for i in 0..40 {
            let p = orbit(i as f32 * 0.4);
            let from_middle = Vec3::new(p.x - 0.5, 0.0, p.z - 0.5).length();
            assert!((from_middle - ORBIT_RADIUS).abs() < 0.01);
            assert!(p.y > END_SURFACE + 25.0);
        }
        // Outside every pillar, wings and all.
        assert!(pillars().iter().all(|p| Vec2::new(p.x - 0.5, p.z - 0.5).length() + p.radius + 6.0 < ORBIT_RADIUS));
    }

    #[test]
    fn the_nearest_crystal_heals() {
        let a = (Entity::from_raw_u32(1).unwrap(), Vec3::new(10.0, 0.0, 0.0));
        let b = (Entity::from_raw_u32(2).unwrap(), Vec3::new(3.0, 0.0, 0.0));
        assert_eq!(nearest_crystal(Vec3::ZERO, [a, b].into_iter()), Some(b));
        assert_eq!(nearest_crystal(Vec3::ZERO, std::iter::empty()), None);
    }
}
