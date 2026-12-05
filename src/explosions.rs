//! Explosions: creepers, ghast fireballs, TNT and beds in the Nether blow holes in the world,
//! throw what was there about, and hurt whoever stands close.

use bevy::prelude::*;
use bevy_replicon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    AppState, Creative,
    body::Body,
    drops::Drop,
    effects::Debris,
    falling::Removed,
    items::Item,
    mobs::Mob,
    net::AvatarOf,
    player::Player,
    props::{Ignite, Prop},
    sound::{PlaySound, Sfx},
    survival::{Hurt, Vitals},
    terrain::{Block, CELL, Material, Terrain},
    villagers::Villager,
};

/// Of the blocks blown away, one in this many is left lying as an item.
const DROP_SHARE: u32 = 4;
/// Damage at the very centre, per metre of radius.
const DAMAGE: f32 = 6.0;

pub struct ExplosionsPlugin;

impl Plugin for ExplosionsPlugin {
    fn build(&self, app: &mut App) {
        app.add_client_message::<Explode>(Channel::Ordered)
            .add_server_message::<Boom>(Channel::Ordered)
            .add_systems(Update, blow.run_if(in_state(AppState::Game)).run_if(crate::net::authority))
            .add_systems(Update, show.run_if(in_state(AppState::Game)));
    }
}

/// Something blows up at `at`, clearing a ball of about `radius` metres.
#[derive(Message, Serialize, Deserialize, Clone, Copy)]
pub struct Explode {
    pub at: Vec3,
    pub radius: f32,
}

/// The flash and the bang, for everyone.
#[derive(Message, Serialize, Deserialize, Clone, Copy)]
struct Boom {
    at: Vec3,
    radius: f32,
}

/// Whether a block withstands explosions.
fn sturdy(material: Material) -> bool {
    material.unbreakable() || material == Material::Obsidian
}

/// The cells an explosion clears: a ball with a ragged edge.
fn crater(terrain: &Terrain, at: Vec3, radius: f32) -> Vec<(IVec3, Block)> {
    let lo = ((at - radius) / CELL).floor().as_ivec3();
    let hi = ((at + radius) / CELL).ceil().as_ivec3();
    let mut cells = Vec::new();
    for z in lo.z..=hi.z {
        for y in lo.y..=hi.y {
            for x in lo.x..=hi.x {
                let cell = IVec3::new(x, y, z);
                let p = (cell.as_vec3() + 0.5) * CELL;
                let ragged =
                    radius * (0.75 + 0.25 * crate::mobs::rand01(((x * 73_856) ^ (y * 19_349) ^ (z * 83_492)) as u32));
                if p.distance(at) > ragged {
                    continue;
                }
                let block = terrain.block(cell);
                if !block.is_air() && !sturdy(block.material) {
                    cells.push((cell, block));
                }
            }
        }
    }
    cells
}

#[allow(clippy::too_many_arguments)]
fn blow(
    mut explosions: MessageReader<FromClient<Explode>>,
    mut terrain: ResMut<Terrain>,
    creative: Res<Creative>,
    vitals: Option<ResMut<Vitals>>,
    mut player: Query<(&Transform, &mut Body), With<Player>>,
    guests: Query<(&Transform, &AvatarOf), Without<Player>>,
    mut mobs: Query<(&mut Mob, &mut Body, &Transform), Without<Player>>,
    mut villagers: Query<(&mut Villager, &Transform), Without<Mob>>,
    props: Query<(Entity, &Prop, &Transform)>,
    (mut drops, mut removed, mut hurts, mut booms, mut ignite): (
        MessageWriter<Drop>,
        MessageWriter<Removed>,
        MessageWriter<ToClients<Hurt>>,
        MessageWriter<ToClients<Boom>>,
        MessageWriter<Ignite>,
    ),
    mut breaks: MessageWriter<crate::props::Break>,
) {
    let mut vitals = vitals;
    for explosion in explosions.read() {
        let Explode { at, radius } = explosion.message;
        let cells = crater(&terrain, at, radius);
        terrain.set_blocks(cells.iter().map(|(c, _)| (*c, Block::AIR)));
        // Some of what was there is thrown about.
        let mut counts: Vec<(Item, u32)> = Vec::new();
        for (_, block) in &cells {
            let Some(item) = Item::mined(block.material, Some(3)) else { continue };
            match counts.iter_mut().find(|(i, _)| *i == item) {
                Some((_, n)) => *n += 1,
                None => counts.push((item, 1)),
            }
        }
        for (i, (item, n)) in counts.into_iter().enumerate() {
            let n = n / DROP_SHARE;
            if n > 0 {
                drops.write(Drop::pop(item, n, at + Vec3::Y * 0.3, i as u32 ^ at.x.to_bits()));
            }
        }
        if !cells.is_empty() {
            removed.write(Removed { cells: cells.iter().map(|(c, _)| *c).collect(), from: at });
        }

        // Everyone near is hurt and thrown back, less the further away.
        let reach = radius * 2.0;
        let harm = |p: Vec3| {
            let d = p.distance(at);
            (d < reach).then(|| {
                let k = 1.0 - d / reach;
                (DAMAGE * radius * k, (p - at).normalize_or(Vec3::Y) * 9.0 * k + Vec3::Y * 4.0 * k)
            })
        };
        if let Ok((transform, mut body)) = player.single_mut()
            && let Some((damage, push)) = harm(transform.translation + Vec3::Y * 0.9)
        {
            if !creative.0
                && let Some(vitals) = vitals.as_mut()
            {
                vitals.damage(damage);
            }
            body.velocity += push;
            body.ground_normal = None;
        }
        for (transform, guest) in &guests {
            if let Some((amount, push)) = harm(transform.translation + Vec3::Y * 0.9) {
                hurts.write(ToClients { targets: SendTargets::Single(guest.0), message: Hurt { amount, push, levitate: 0.0 } });
            }
        }
        for (mut mob, mut body, transform) in &mut mobs {
            if let Some((damage, _)) = harm(transform.translation + Vec3::Y * 0.5) {
                mob.hit(&mut body, damage, at, transform.translation);
            }
        }
        for (mut villager, transform) in &mut villagers {
            if let Some((damage, _)) = harm(transform.translation + Vec3::Y * 0.9) {
                villager.hurt(damage);
            }
        }
        // Props are knocked loose; dynamite goes off in turn.
        for (entity, prop, transform) in &props {
            if transform.translation.distance(at) < radius + 0.5 {
                if prop.0 == crate::items::PropKind::Tnt {
                    ignite.write(Ignite(entity));
                } else {
                    breaks.write(crate::props::Break(entity));
                }
            }
        }
        booms.write(ToClients { targets: SendTargets::All, message: Boom { at, radius } });
    }
}

fn show(mut booms: MessageReader<Boom>, mut sounds: MessageWriter<PlaySound>, mut debris: MessageWriter<Debris>) {
    for boom in booms.read() {
        sounds.write(PlaySound { volume: 1.6, ..PlaySound::at(Sfx::Explode, boom.at) });
        for (i, material) in [Material::Stone, Material::Dirt, Material::Cobblestone].into_iter().enumerate() {
            let offset = Vec3::new(i as f32 - 1.0, 0.2, (i as f32 * 2.1).sin()) * boom.radius * 0.3;
            debris.write(Debris { at: boom.at + offset, size: boom.radius, material });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crater_spares_bedrock_and_obsidian() {
        let mut terrain = Terrain::new(9);
        let h = terrain.surface_height(3.0, 3.0);
        let at = Vec3::new(3.0, h - 1.0, 3.0);
        let obsidian = ((at + Vec3::X * 0.3) / CELL).floor().as_ivec3();
        terrain.set_blocks([(obsidian, Block::solid(Material::Obsidian))]);
        let cells = crater(&terrain, at, 2.0);
        assert!(cells.len() > 500, "{} cells", cells.len());
        assert!(cells.iter().all(|(c, _)| *c != obsidian));
    }
}
