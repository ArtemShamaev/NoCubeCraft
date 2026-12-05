//! The player's hands: digging, building, chopping, fighting, using things.

use avian3d::prelude::*;
use bevy::{input::mouse::AccumulatedMouseScroll, prelude::*};

use crate::{
    AppState, Creative, Mode,
    beds::Sleep,
    body::Body,
    building::{self, BlockSize, BuildTool},
    containers::OpenContainer,
    drops::Drop,
    effects::Debris,
    explosions::Explode,
    falling::{Activate, Removed},
    hud::{Progress, Toast},
    items::{HOTBAR, Inventory, Item, PropKind, Tool, ToolKind},
    mobs::{Attack, Mob, MobKind, Order, OrderKind, rand01},
    shulkers::Bullet,
    player::{self, Player, PlayerCamera},
    portals::Light,
    props::{Break, Ignite, Place, Prop},
    sky::TimeOfDay,
    sound::{PlaySound, Sfx},
    survival::Vitals,
    terrain::{Block, CELL, Material, Shape, Terrain, TerrainChunk, is_nether},
    trade::OpenTrader,
    villagers::Trader,
};

const REACH: f32 = 5.0;
const ATTACK_REACH: f32 = 3.5;
const BREAK_PROP_SECS: f32 = 0.5;
const ATTACK_SECS: f32 = 0.45;
/// Holding the button repeats placing (and creative digging) this often.
const REPEAT_SECS: f32 = 0.22;
/// Chance per grass block dug of finding seeds, per leaf block of a stick, and per gravel block
/// of flint instead of gravel.
const SEED_CHANCE: f32 = 0.02;
const STICK_CHANCE: f32 = 0.03;
const FLINT_CHANCE: f32 = 0.1;
/// Chance that gilded blackstone gives gold instead of itself.
const GILDED_GOLD_CHANCE: f32 = 0.3;
/// Seconds of chewing before food is eaten.
const EAT_SECS: f32 = 1.6;
/// Uses of flint and steel before it wears out.
const FLINT_USES: u32 = 64;
/// How hard a bed in the Nether blows up.
const BED_BLAST: f32 = 2.5;
/// Zombies this close keep the player awake.
const SLEEP_SAFE_RADIUS: f32 = 16.0;

pub struct InteractionPlugin;

impl Plugin for InteractionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BuildTool>()
            .add_systems(OnEnter(AppState::Game), spawn_ghost)
            .add_systems(Startup, |mut gizmos: ResMut<GizmoConfigStore>| {
                gizmos.config_mut::<DefaultGizmoConfigGroup>().0.line.width = 1.0;
            })
            .add_systems(
                Update,
                (select_slot, switch_tool, aim, (primary, secondary), show_target)
                    .chain()
                    .run_if(in_state(Mode::Playing)),
            )
            .add_systems(OnExit(Mode::Playing), (stop_progress, hide_ghost));
    }
}

fn select_slot(keys: Res<ButtonInput<KeyCode>>, scroll: Res<AccumulatedMouseScroll>, mut inventory: ResMut<Inventory>) {
    const KEYS: [KeyCode; HOTBAR] = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ];
    if let Some(i) = KEYS.iter().position(|&k| keys.just_pressed(k)) {
        inventory.selected = i;
    }
    if scroll.delta.y != 0.0 {
        let steps = scroll.delta.y.signum() as i32;
        inventory.selected = (inventory.selected as i32 - steps).rem_euclid(HOTBAR as i32) as usize;
    }
}

fn switch_tool(keys: Res<ButtonInput<KeyCode>>, mut tool: ResMut<BuildTool>, mut toast: ResMut<Toast>) {
    if keys.just_pressed(KeyCode::KeyR) {
        tool.size = tool.size.next();
        toast.show(format!("Размер блока: {}", tool.size.name()));
    }
    if keys.just_pressed(KeyCode::KeyF) {
        tool.shape = tool.shape.next();
        toast.show(format!("Форма: {}", tool.shape.name()));
    }
}

fn stop_progress(mut progress: ResMut<Progress>) {
    progress.0 = None;
}

/// What the crosshair points at this frame.
#[derive(Default)]
enum Target {
    #[default]
    Nothing,
    Block {
        cell: IVec3,
        normal: IVec3,
        point: Vec3,
    },
    Entity {
        entity: Entity,
        distance: f32,
    },
}

#[derive(Resource, Default)]
struct Aim(Target);

fn aim(
    mut commands: Commands,
    terrain: Res<Terrain>,
    spatial_query: SpatialQuery,
    camera: Single<&GlobalTransform, With<PlayerCamera>>,
    player: Query<(), (With<Player>, With<Body>)>,
    chunks: Query<(), With<TerrainChunk>>,
) {
    if player.is_empty() {
        commands.insert_resource(Aim(Target::Nothing));
        return;
    }
    let origin = camera.translation();
    let dir = camera.forward();
    let block = terrain.raycast(origin, *dir, REACH);
    // Props and creatures are physics objects; chunk colliders are skipped, blocks come from the grid.
    let thing = spatial_query
        .cast_ray_predicate(origin, dir, REACH, true, &SpatialQueryFilter::default(), &|e| !chunks.contains(e));
    let target = match (block, thing) {
        (Some(b), Some(t)) if t.distance < b.distance => Target::Entity { entity: t.entity, distance: t.distance },
        (Some(b), _) => Target::Block { cell: b.cell, normal: b.normal, point: origin + dir * b.distance },
        (None, Some(t)) => Target::Entity { entity: t.entity, distance: t.distance },
        (None, None) => Target::Nothing,
    };
    commands.insert_resource(Aim(target));
}

/// Hardness: seconds to dig one 25 cm block by hand.
fn dig_seconds(material: Material) -> f32 {
    match material {
        Material::Air => 0.0,
        Material::Leaves => 0.004,
        Material::Grass
        | Material::Dirt
        | Material::Sand
        | Material::Snow
        | Material::Gravel
        | Material::Clay
        | Material::SoulSand => 0.012,
        Material::Glowstone | Material::Shroomlight => 0.01,
        Material::Sculk | Material::WartBlock | Material::WarpedWartBlock => 0.012,
        Material::SculkSensor | Material::SculkShrieker => 0.02,
        Material::Netherrack | Material::CrimsonNylium | Material::WarpedNylium => 0.025,
        Material::QuartzOre => 0.08,
        Material::NetherGoldOre => 0.05,
        Material::GoldOre | Material::GildedBlackstone => 0.15,
        Material::GoldBlock | Material::BlackstoneBricks => 0.18,
        Material::AncientDebris => 0.5,
        Material::NetheriteBlock => 0.9,
        Material::Magma => 0.06,
        Material::NetherBrick | Material::EndStone => 0.12,
        Material::Basalt | Material::Blackstone | Material::Purpur | Material::EndStoneBricks => 0.15,
        Material::Deepslate => 0.18,
        Material::DeepslateBricks | Material::DeepslateTiles => 0.2,
        Material::Cactus => 0.02,
        Material::Ice | Material::Sandstone => 0.06,
        Material::Wood
        | Material::Planks
        | Material::Brace
        | Material::Cache
        | Material::CrimsonStem
        | Material::WarpedStem => 0.04,
        Material::Activator => 0.08,
        Material::Stone
        | Material::Cobblestone
        | Material::MossyCobblestone
        | Material::Bricks
        | Material::CoalOre
        | Material::IronOre => 0.12,
        Material::Spawner => 0.2,
        Material::DiamondOre | Material::EmeraldOre => 0.2,
        Material::Obsidian => 1.1,
        // Never dug: see `primary`.
        Material::Bedrock | Material::EndPortalFrame | Material::EndPortalFrameEye | Material::ReinforcedDeepslate => {
            1.0
        }
    }
}

fn tool_for(material: Material) -> ToolKind {
    match material {
        Material::Stone
        | Material::Bricks
        | Material::CoalOre
        | Material::IronOre
        | Material::DiamondOre
        | Material::Sandstone
        | Material::Ice
        | Material::Activator
        | Material::Netherrack
        | Material::Glowstone
        | Material::Obsidian
        | Material::Bedrock
        | Material::Cobblestone
        | Material::MossyCobblestone
        | Material::Spawner
        | Material::EmeraldOre
        | Material::NetherBrick
        | Material::QuartzOre
        | Material::Basalt
        | Material::Blackstone
        | Material::CrimsonNylium
        | Material::WarpedNylium
        | Material::Magma
        | Material::EndStone
        | Material::Purpur
        | Material::EndStoneBricks
        | Material::EndPortalFrame
        | Material::EndPortalFrameEye
        | Material::Deepslate
        | Material::DeepslateBricks
        | Material::DeepslateTiles
        | Material::ReinforcedDeepslate
        | Material::GoldOre
        | Material::NetherGoldOre
        | Material::GoldBlock
        | Material::AncientDebris
        | Material::NetheriteBlock
        | Material::BlackstoneBricks
        | Material::GildedBlackstone => ToolKind::Pickaxe,
        Material::Wood
        | Material::Planks
        | Material::Leaves
        | Material::Cactus
        | Material::Brace
        | Material::Cache
        | Material::CrimsonStem
        | Material::WarpedStem
        | Material::WartBlock
        | Material::WarpedWartBlock
        | Material::Shroomlight => ToolKind::Axe,
        _ => ToolKind::Shovel,
    }
}

fn tool_speed(tool: Option<Tool>, material: Material) -> f32 {
    tool.filter(|t| t.kind == tool_for(material)).map_or(1.0, |t| t.speed)
}

/// Cells of the block-sized region holding `cell`, and the solid ones' blocks.
fn dig_region(terrain: &Terrain, cell: IVec3, size: BlockSize) -> Vec<(IVec3, Block)> {
    let n = size.cells();
    let origin = building::dig_origin(cell, n);
    let mut cells = Vec::new();
    for z in 0..n {
        for y in 0..n {
            for x in 0..n {
                let c = origin + IVec3::new(x, y, z);
                let block = terrain.block(c);
                if !block.is_air() {
                    cells.push((c, block));
                }
            }
        }
    }
    cells
}

/// Particles and sounds that confirm what the hands did.
#[derive(bevy::ecs::system::SystemParam)]
struct Feedback<'w> {
    debris: MessageWriter<'w, Debris>,
    sounds: MessageWriter<'w, PlaySound>,
    removed: MessageWriter<'w, Removed>,
    drops: MessageWriter<'w, Drop>,
    attacks: MessageWriter<'w, Attack>,
    breaks: MessageWriter<'w, Break>,
}

impl Feedback<'_> {
    /// Dug-out blocks: a burst of their most common material and its sound.
    fn dug(&mut self, region: &[(IVec3, Block)], size: BlockSize, from: Vec3) {
        let Some((_, first)) = region.first() else { return };
        // Whatever this held up may now fall.
        self.removed.write(Removed { cells: region.iter().map(|(c, _)| *c).collect(), from });
        let material = region
            .iter()
            .map(|(_, b)| b.material)
            .max_by_key(|m| region.iter().filter(|(_, b)| b.material == *m).count())
            .unwrap_or(first.material);
        let center = region_center(region, size);
        self.debris.write(Debris { at: center, size: size.cells() as f32 * CELL, material });
        let sfx = match tool_for(material) {
            ToolKind::Pickaxe => Sfx::DigStone,
            ToolKind::Axe => Sfx::DigWood,
            ToolKind::Shovel | ToolKind::Sword => Sfx::DigSoft,
        };
        self.sounds.write(PlaySound::at(sfx, center));
    }

    /// Items left lying where something was dug or broken.
    fn drop(&mut self, items: &[(Item, u32)], at: Vec3) {
        for (i, &(item, count)) in items.iter().enumerate().filter(|(_, (_, n))| *n > 0) {
            self.drops.write(Drop::pop(item, count, at, i as u32 ^ at.x.to_bits() ^ at.z.to_bits()));
        }
    }
}

fn region_center(region: &[(IVec3, Block)], size: BlockSize) -> Vec3 {
    let n = size.cells();
    building::dig_origin(region[0].0, n).as_vec3() * CELL + Vec3::splat(n as f32 * CELL / 2.0)
}

/// Work in progress on whatever the left button holds: a block region, a prop.
#[derive(Default)]
struct Work {
    key: Option<(IVec3, BlockSize, Option<Entity>)>,
    done: f32,
    repeat: f32,
}

/// Left button: dig, chop, break props, attack.
fn primary(
    time: Res<Time>,
    mouse: Res<ButtonInput<MouseButton>>,
    cursor: Single<&bevy::window::CursorOptions>,
    aim: Res<Aim>,
    tool_settings: Res<BuildTool>,
    creative: Res<Creative>,
    player: Single<&Transform, (With<Player>, With<Body>)>,
    mut terrain: ResMut<Terrain>,
    mut inventory: ResMut<Inventory>,
    mut toast: ResMut<Toast>,
    mut progress: ResMut<Progress>,
    props: Query<&Transform, With<Prop>>,
    mobs: Query<(&Mob, &Transform), Without<Player>>,
    bullets: Query<(), With<Bullet>>,
    (mut work, mut attack_cooldown): (Local<Work>, Local<f32>),
    mut feedback: Feedback,
) {
    let dt = time.delta_secs();
    *attack_cooldown -= dt;
    work.repeat -= dt;
    if !mouse.pressed(MouseButton::Left) || !player::cursor_grabbed(&cursor) {
        // Only what digging showed; the bar may be counting something else, like eating.
        if work.key.is_some() {
            progress.0 = None;
        }
        *work = Work::default();
        return;
    }
    let tool = inventory.selected_tool();

    match aim.0 {
        Target::Nothing => {
            work.key = None;
            progress.0 = None;
        }
        Target::Entity { entity, distance, .. } => {
            if let Ok((mob, transform)) = mobs.get(entity) {
                work.key = None;
                progress.0 = None;
                if distance <= ATTACK_REACH && *attack_cooldown <= 0.0 && mob.alive() {
                    *attack_cooldown = ATTACK_SECS;
                    let damage = tool.map_or(1.5, |t| t.damage);
                    feedback.attacks.write(Attack { mob: entity, damage, from: player.translation });
                    inventory.wear_selected(1);
                    feedback.sounds.write(PlaySound::at(Sfx::Hit, transform.translation + Vec3::Y));
                }
                return;
            }
            // A shulker's bullet bursts at a blow.
            if bullets.contains(entity) {
                if *attack_cooldown <= 0.0 {
                    *attack_cooldown = ATTACK_SECS;
                    feedback.breaks.write(Break(entity));
                }
                return;
            }
            let Ok(prop_transform) = props.get(entity) else { return };
            let key = (IVec3::ZERO, tool_settings.size, Some(entity));
            if work.key != Some(key) {
                *work = Work { key: Some(key), ..default() };
            }
            work.done += if creative.0 { 1.0 } else { dt / BREAK_PROP_SECS };
            progress.0 = Some(work.done);
            if work.done < 1.0 {
                return;
            }
            *work = Work::default();
            progress.0 = None;
            feedback.breaks.write(Break(entity));
            feedback.sounds.write(PlaySound::at(Sfx::DigWood, prop_transform.translation));
        }
        Target::Block { cell, .. } => {
            let size = tool_settings.size;
            let mut region = dig_region(&terrain, cell, size);
            // The bottom of the world stays, whatever is done to it.
            region.retain(|(_, b)| !b.material.unbreakable());
            if region.is_empty() {
                return;
            }
            let key = (building::dig_origin(cell, size.cells()), size, None);
            if work.key != Some(key) {
                *work = Work { key: Some(key), done: 0.0, repeat: work.repeat };
            }
            if creative.0 {
                // Instant, repeating while held.
                if work.repeat > 0.0 {
                    return;
                }
                work.repeat = REPEAT_SECS;
                terrain.set_blocks(region.iter().map(|(c, _)| (*c, Block::AIR)));
                feedback.dug(&region, size, player.translation);
                return;
            }
            let seconds: f32 = region.iter().map(|(_, b)| dig_seconds(b.material) / tool_speed(tool, b.material)).sum();
            work.done += dt / seconds.max(0.05);
            progress.0 = Some(work.done);
            if work.done < 1.0 {
                return;
            }
            *work = Work::default();
            progress.0 = None;
            feedback.dug(&region, size, player.translation);
            let items = dig(&mut terrain, &mut inventory, &mut toast, &region, tool);
            feedback.drop(&items, region_center(&region, size));
        }
    }
}

fn dig(
    terrain: &mut Terrain,
    inventory: &mut Inventory,
    toast: &mut Toast,
    region: &[(IVec3, Block)],
    tool: Option<Tool>,
) -> Vec<(Item, u32)> {
    terrain.set_blocks(region.iter().map(|(c, _)| (*c, Block::AIR)));
    let pickaxe = tool.filter(|t| t.kind == ToolKind::Pickaxe).map(|t| t.tier);
    let mut counts: Vec<(Item, u32)> = Vec::new();
    let mut add_n = |item: Item, count: u32| match counts.iter_mut().find(|(i, _)| *i == item) {
        Some((_, n)) => *n += count,
        None => counts.push((item, count)),
    };
    let mut used_tool = 0;
    let mut lost_ore = None;
    for (cell, block) in region {
        let mut add = |item: Item| add_n(item, 1);
        let roll = chance(*cell);
        match Item::mined(block.material, pickaxe) {
            Some(Item::Gravel) if roll < FLINT_CHANCE => add(Item::Flint),
            Some(Item::GildedBlackstone) if roll < GILDED_GOLD_CHANCE => add(Item::GoldIngot),
            Some(item) => add(item),
            None => {
                if matches!(
                    block.material,
                    Material::IronOre
                        | Material::GoldOre
                        | Material::NetherGoldOre
                        | Material::DiamondOre
                        | Material::EmeraldOre
                        | Material::Obsidian
                        | Material::AncientDebris
                        | Material::NetheriteBlock
                ) {
                    lost_ore = Some(block.material);
                }
            }
        }
        if block.material == Material::Grass && chance(*cell + IVec3::Y) < SEED_CHANCE {
            add(Item::Seeds);
        }
        if block.material == Material::Leaves && roll < STICK_CHANCE {
            add(Item::Stick);
        }
        if block.material == Material::Cache {
            let (item, count) = loot(roll);
            add_n(item, count);
        }
        if tool.is_some_and(|t| t.kind == tool_for(block.material)) {
            used_tool += 1;
        }
    }
    inventory.wear_selected(used_tool);
    match lost_ore {
        Some(Material::IronOre) => toast.show("Железо добывается каменной киркой или лучше".into()),
        Some(Material::Obsidian) => toast.show("Обсидиан добывается только алмазной киркой".into()),
        Some(Material::AncientDebris | Material::NetheriteBlock) => {
            toast.show("Древние обломки и незерит добываются только алмазной киркой".into())
        }
        Some(Material::GoldOre) => toast.show("Золото добывается железной киркой или лучше".into()),
        Some(Material::NetherGoldOre) => toast.show("Золото Незера добывается киркой".into()),
        Some(_) => toast.show("Алмазы и изумруды добываются железной киркой или лучше".into()),
        None => {}
    }
    counts
}

/// What one cell of a ruin's cache holds.
fn loot(roll: f32) -> (Item, u32) {
    const TABLE: [(f32, Item, u32); 9] = [
        (0.24, Item::Arrow, 4),
        (0.40, Item::IronIngot, 2),
        (0.52, Item::Bone, 2),
        (0.60, Item::Diamond, 1),
        (0.66, Item::Emerald, 1),
        (0.72, Item::Bow, 1),
        (0.80, Item::Gunpowder, 2),
        (0.90, Item::Bread, 2),
        (1.00, Item::Coal, 4),
    ];
    TABLE.iter().find(|(p, ..)| roll < *p).map_or((Item::Coal, 1), |&(_, item, n)| (item, n))
}

/// A repeatable pseudo-random number in [0, 1) for a cell.
fn chance(cell: IVec3) -> f32 {
    let mut h = (cell.x as u32).wrapping_mul(73_856_093)
        ^ (cell.y as u32).wrapping_mul(19_349_663)
        ^ (cell.z as u32).wrapping_mul(83_492_791);
    h = h.wrapping_mul(2_654_435_761);
    (h >> 8) as f32 / 16_777_216.0
}

/// Where a right click would build: the block's corner cell and the empty cells it fills
/// (relative to that corner), with their shapes.
fn placement(
    aim: &Aim,
    tool: &BuildTool,
    camera: &GlobalTransform,
    terrain: &Terrain,
) -> Option<(IVec3, Vec<(IVec3, Shape)>)> {
    let Target::Block { cell, normal, .. } = aim.0 else { return None };
    let n = tool.size.cells();
    let origin = building::place_origin(cell, normal, n);
    let dir = building::facing(*camera.forward());
    let free = building::compose(tool.shape, n, dir)
        .into_iter()
        .filter(|(p, _)| terrain.block(origin + *p).is_air())
        .collect();
    Some((origin, free))
}

/// Whether a cell overlaps the player's capsule (approximated by its box).
fn blocks_player(cell: IVec3, feet: Vec3) -> bool {
    let lo = cell.as_vec3() * CELL;
    let hi = lo + CELL;
    let r = player::RADIUS - 0.02;
    lo.x < feet.x + r
        && hi.x > feet.x - r
        && lo.z < feet.z + r
        && hi.z > feet.z - r
        && lo.y < feet.y + player::HEIGHT
        && hi.y > feet.y + 0.02
}

/// Things the right button can set off.
#[derive(bevy::ecs::system::SystemParam)]
struct Uses<'w> {
    places: MessageWriter<'w, Place>,
    sounds: MessageWriter<'w, PlaySound>,
    activate: MessageWriter<'w, Activate>,
    orders: MessageWriter<'w, Order>,
    sleep: MessageWriter<'w, Sleep>,
    lights: MessageWriter<'w, Light>,
    ignite: MessageWriter<'w, Ignite>,
    explode: MessageWriter<'w, Explode>,
    breaks: MessageWriter<'w, Break>,
    boost: MessageWriter<'w, crate::flight::UseBooster>,
}

/// Right button: build, place props, eat, sleep, open the furnace, trade, light portals.
fn secondary(
    mut commands: Commands,
    time: Res<Time>,
    mouse: Res<ButtonInput<MouseButton>>,
    cursor: Single<&bevy::window::CursorOptions>,
    aim: Res<Aim>,
    (tool, creative): (Res<BuildTool>, Res<Creative>),
    camera: Single<&GlobalTransform, With<PlayerCamera>>,
    player: Single<(&mut Player, &mut Transform), With<Body>>,
    mut terrain: ResMut<Terrain>,
    mut inventory: ResMut<Inventory>,
    (mut vitals, mut toast, mut progress): (ResMut<Vitals>, ResMut<Toast>, ResMut<Progress>),
    (time_of_day, mut mode, mut open): (Res<TimeOfDay>, ResMut<NextState<Mode>>, ResMut<OpenContainer>),
    props: Query<(&Prop, &Transform), Without<Player>>,
    (mobs, traders): (Query<(&Mob, &Transform), Without<Player>>, Query<&Trader>),
    (mut repeat, mut eating): (Local<f32>, Local<Option<f32>>),
    mut uses: Uses,
) {
    *repeat -= time.delta_secs();
    let pressed = mouse.just_pressed(MouseButton::Right);
    if !mouse.pressed(MouseButton::Right) || !player::cursor_grabbed(&cursor) {
        *repeat = 0.0;
        if eating.take().is_some() {
            progress.0 = None;
        }
        return;
    }
    let (mut player, mut transform) = player.into_inner();
    let feet = transform.translation;
    let selected = inventory.selected();

    if pressed {
        let flint = selected.is_some_and(|s| s.item == Item::FlintAndSteel);
        // Beds, furnaces and the like work whatever is in hand.
        if let Target::Entity { entity, .. } = aim.0
            && let Ok((prop, at)) = props.get(entity)
        {
            match prop.0 {
                PropKind::Furnace | PropKind::CraftingTable | PropKind::Chest => {
                    *open = match prop.0 {
                        PropKind::Furnace => OpenContainer::Furnace(entity),
                        PropKind::Chest => OpenContainer::Chest(entity),
                        _ => OpenContainer::Workbench,
                    };
                    mode.set(Mode::Inventory);
                    return;
                }
                // Beds don't work in the Nether: they blow up.
                PropKind::Bed if is_nether(at.translation) => {
                    uses.breaks.write(Break(entity));
                    uses.explode.write(Explode { at: at.translation + Vec3::Y * 0.3, radius: BED_BLAST });
                    return;
                }
                PropKind::Bed => {
                    player.spawn = feet;
                    if !time_of_day.is_night() {
                        toast.show("Точка возрождения сохранена. Спать можно только ночью".into());
                    } else if mobs.iter().any(|(m, t)| m.hostile() && t.translation.distance(feet) < SLEEP_SAFE_RADIUS)
                    {
                        toast.show("Рядом монстры, уснуть не получится".into());
                    } else {
                        // Lie down along the bed, on top of it.
                        transform.translation = at.translation + Vec3::Y * 0.42;
                        player.yaw = at.rotation.to_euler(EulerRot::YXZ).0;
                        uses.sleep.write(Sleep(true));
                        mode.set(Mode::Sleeping);
                        toast.show("Точка возрождения сохранена".into());
                    }
                    return;
                }
                PropKind::Tnt if flint => {
                    uses.ignite.write(Ignite(entity));
                    wear_flint(&mut inventory, &creative);
                    return;
                }
                _ => {}
            }
        }

        // Villagers trade.
        if let Target::Entity { entity, .. } = aim.0
            && let Ok(trader) = traders.get(entity)
        {
            commands.insert_resource(OpenTrader(*trader));
            mode.set(Mode::Trade);
            return;
        }

        // Bones win wolves over; a dog sits or follows when clicked.
        if let Target::Entity { entity, .. } = aim.0
            && let Ok((mob, _)) = mobs.get(entity)
        {
            if mob.tame {
                uses.orders.write(Order { mob: entity, order: OrderKind::Sit });
                return;
            }
            if mob.kind == MobKind::Piglin
                && mob.alive()
                && mob.barter.is_none()
                && mob.angry <= 0.0
                && selected.is_some_and(|s| s.item == Item::GoldIngot)
            {
                if !creative.0 {
                    inventory.consume_selected(1);
                }
                uses.orders.write(Order { mob: entity, order: OrderKind::Barter });
                return;
            }
            if mob.kind == MobKind::Wolf && mob.alive() && selected.is_some_and(|s| s.item == Item::Bone) {
                if !creative.0 {
                    inventory.consume_selected(1);
                }
                let roll = rand01(entity.to_bits() as u32 ^ (time.elapsed_secs() * 1000.0) as u32);
                uses.orders.write(Order { mob: entity, order: OrderKind::Tame(roll) });
                return;
            }
        }

        if let Target::Block { cell, normal, .. } = aim.0 {
            if terrain.block(cell).material == Material::Activator {
                uses.activate.write(Activate { cell, from: feet });
                return;
            }
            if flint {
                match crate::portals::find_frame(&terrain, cell + normal) {
                    Some(portal) => {
                        uses.lights.write(Light(portal));
                        uses.sounds.write(PlaySound::at(Sfx::Fuse, (cell + normal).as_vec3() * CELL));
                        wear_flint(&mut inventory, &creative);
                    }
                    None => toast
                        .show("Огниво зажигает портал (рамку из обсидиана, проём не меньше 1×2 м) и динамит".into()),
                }
                return;
            }
        }

        let Some(stack) = selected else { return };
        if stack.item == Item::JetBooster {
            uses.boost.write(crate::flight::UseBooster);
            return;
        }
        if stack.item == Item::Glue {
            // Glue smears over a whole block-sized region; on glued blocks it wipes off.
            let Target::Block { cell, .. } = aim.0 else { return };
            let glue = !terrain.block(cell).glued;
            let region = dig_region(&terrain, cell, tool.size);
            let at = (cell.as_vec3() + 0.5) * CELL;
            terrain.set_blocks(region.into_iter().map(|(c, b)| (c, Block { glued: glue, ..b })));
            uses.sounds.write(PlaySound::at(Sfx::DigSoft, at));
            if glue && !creative.0 {
                inventory.consume_selected(1);
            }
            return;
        }
        if let Some(kind) = stack.item.prop() {
            let Target::Block { cell, normal, point } = aim.0 else { return };
            if normal != IVec3::Y {
                toast.show("Ставится только сверху на блок".into());
                return;
            }
            let ground = terrain.block(cell).material;
            if kind == PropKind::Wheat && !matches!(ground, Material::Grass | Material::Dirt) {
                toast.show("Семена сажают в землю или траву".into());
                return;
            }
            if kind == PropKind::NetherWart && ground != Material::SoulSand {
                toast.show("Незер-нарост сажают на песок душ".into());
                return;
            }
            let solid = matches!(kind, PropKind::Furnace | PropKind::Bed | PropKind::Tnt);
            if solid && point.with_y(feet.y).distance(feet) < player::RADIUS + 0.9 {
                toast.show("Слишком близко к себе".into());
                return;
            }
            // Face the player, standing exactly on top of the clicked block.
            let to_player = (feet - point).with_y(0.0);
            let yaw = (-to_player.x).atan2(-to_player.z);
            let at = point.with_y((cell.y + 1) as f32 * CELL);
            uses.places.write(Place { kind, at, yaw });
            uses.sounds.write(PlaySound::at(Sfx::Place, at));
            if !creative.0 {
                inventory.consume_selected(1);
            }
            return;
        }
    }

    // Food is chewed for a moment while the button is held.
    if let Some((hunger, health)) = selected.and_then(|s| s.item.food()) {
        if pressed && !vitals.can_eat() {
            toast.show("Вы не голодны".into());
        }
        if !vitals.can_eat() {
            return;
        }
        let chewed = eating.unwrap_or(0.0) + time.delta_secs();
        *eating = Some(chewed);
        progress.0 = Some(chewed / EAT_SECS);
        if chewed >= EAT_SECS {
            vitals.eat(hunger, health);
            inventory.consume_selected(1);
            uses.sounds.write(PlaySound::ui(Sfx::Eat));
            *eating = None;
            progress.0 = None;
        }
        return;
    }
    if eating.take().is_some() {
        progress.0 = None;
    }

    // Building with blocks, repeating while the button is held.
    let Some(stack) = selected else { return };
    let Some(material) = stack.item.material() else { return };
    if *repeat > 0.0 {
        return;
    }
    *repeat = REPEAT_SECS;
    let Some((origin, cells)) = placement(&aim, &tool, &camera, &terrain) else { return };
    if cells.is_empty() {
        return;
    }
    if cells.iter().any(|(p, _)| blocks_player(origin + *p, feet)) {
        toast.show("Мешаете сами себе".into());
        return;
    }
    let needed = cells.len() as u32;
    if !creative.0 && stack.count < needed {
        toast.show(format!("Нужно {needed} × «{}», есть {}", stack.item.name(), stack.count));
        return;
    }
    uses.sounds.write(PlaySound::at(Sfx::Place, (origin + cells[0].0).as_vec3() * CELL));
    terrain.set_blocks(cells.into_iter().map(|(p, shape)| (origin + p, Block::new(material, shape))));
    if !creative.0 {
        inventory.consume_selected(needed);
    }
}

/// Flint and steel lasts a number of strikes.
fn wear_flint(inventory: &mut Inventory, creative: &Creative) {
    if creative.0 {
        return;
    }
    let slot = &mut inventory.slots[inventory.selected];
    if let Some(stack) = slot {
        stack.wear += 1;
        if stack.wear >= FLINT_USES {
            *slot = None;
        }
    }
}

#[derive(Component)]
struct Ghost;

fn spawn_ghost(mut commands: Commands, mut materials: ResMut<Assets<StandardMaterial>>) {
    commands.spawn((
        Ghost,
        DespawnOnExit(AppState::Game),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgba(0.85, 0.92, 1.0, 0.14),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            cull_mode: None,
            ..default()
        })),
        bevy::light::NotShadowCaster,
        Transform::default(),
        Visibility::Hidden,
    ));
}

fn hide_ghost(mut ghost: Query<&mut Visibility, With<Ghost>>) {
    for mut v in &mut ghost {
        *v = Visibility::Hidden;
    }
}

/// Outlines what digging would take and previews what building would add.
fn show_target(
    mut commands: Commands,
    mut gizmos: Gizmos,
    aim: Res<Aim>,
    tool: Res<BuildTool>,
    inventory: Res<Inventory>,
    terrain: Res<Terrain>,
    progress: Res<Progress>,
    camera: Single<&GlobalTransform, With<PlayerCamera>>,
    ghost: Single<(Entity, &mut Transform, &mut Visibility), With<Ghost>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut shown: Local<Option<Vec<(IVec3, Shape)>>>,
) {
    let (ghost_entity, mut ghost_transform, mut ghost_visibility) = ghost.into_inner();
    let building = inventory.selected().is_some_and(|s| s.item.material().is_some());
    match aim.0 {
        Target::Block { cell, .. } => {
            let n = tool.size.cells();
            let origin = building::dig_origin(cell, n);
            let size = Vec3::splat(n as f32 * CELL + 0.01);
            let center = origin.as_vec3() * CELL + size / 2.0 - 0.005;
            let k = progress.0.unwrap_or(0.0).clamp(0.0, 1.0);
            // A faint dark outline that warms up while digging, so it never hides the block.
            let color = Color::srgba(0.05 + 0.6 * k, 0.05 + 0.2 * k, 0.05, 0.22 + 0.4 * k);
            gizmos.cube(Transform::from_translation(center).with_scale(size), color);
        }
        Target::Entity { .. } | Target::Nothing => {}
    }

    let preview = building.then(|| placement(&aim, &tool, &camera, &terrain)).flatten();
    match preview {
        Some((origin, cells)) if !cells.is_empty() => {
            if shown.as_ref() != Some(&cells) {
                commands.entity(ghost_entity).insert(Mesh3d(meshes.add(building::ghost_mesh(&cells))));
                *shown = Some(cells);
            }
            ghost_transform.translation = origin.as_vec3() * CELL;
            *ghost_visibility = Visibility::Inherited;
        }
        _ => *ghost_visibility = Visibility::Hidden,
    }
}
