//! Trading with villagers for emeralds, as in Minecraft 1.3: every villager has a few offers,
//! drawn from what their profession deals in. A deal is between the player and the villager
//! alone, so it happens right where the player is.

use bevy::prelude::*;

use crate::{
    Mode,
    drops::Drop,
    icons::ItemIcons,
    items::{Inventory, Item, Stack},
    mobs::rand01,
    player::Player,
    sound::{PlaySound, Sfx},
    ui,
    villagers::{Profession, Trader},
};

pub struct TradePlugin;

impl Plugin for TradePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(Mode::Trade), spawn_screen)
            .add_systems(Update, (refresh, close).run_if(in_state(Mode::Trade)));
    }
}

/// The villager whose offers are open.
#[derive(Resource, Clone, Copy)]
pub struct OpenTrader(pub Trader);

/// This many of one thing for that many of another.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Offer {
    pub give: (Item, u32),
    pub get: (Item, u32),
}

/// What a profession may offer: an item and the range of how many, each way.
type Template = ((Item, u32, u32), (Item, u32, u32));

fn templates(profession: Profession) -> &'static [Template] {
    use Item::*;
    // Blocks and ores come in 25 cm cells, so they trade by the dozen.
    match profession {
        Profession::Farmer => &[
            ((Wheat, 18, 22), (Emerald, 1, 1)),
            ((Wool, 14, 22), (Emerald, 1, 1)),
            ((Chicken, 14, 18), (Emerald, 1, 1)),
            ((Emerald, 1, 1), (Bread, 2, 4)),
            ((Emerald, 1, 1), (Arrow, 8, 12)),
            ((Emerald, 1, 1), (CookedChicken, 5, 7)),
        ],
        Profession::Librarian => &[
            ((Feather, 20, 30), (Emerald, 1, 1)),
            ((Thread, 18, 26), (Emerald, 1, 1)),
            ((Emerald, 1, 2), (Torch, 12, 16)),
            ((Emerald, 3, 5), (Glue, 8, 12)),
            ((Emerald, 4, 6), (Brace, 4, 8)),
            ((Emerald, 9, 12), (Activator, 1, 1)),
        ],
        Profession::Priest => &[
            ((RottenFlesh, 30, 40), (Emerald, 1, 1)),
            ((Bone, 14, 20), (Emerald, 1, 1)),
            ((Emerald, 1, 1), (Glowstone, 16, 24)),
            ((Emerald, 2, 3), (Obsidian, 16, 24)),
            ((Emerald, 1, 2), (Gunpowder, 2, 4)),
        ],
        Profession::Blacksmith => &[
            ((Coal, 48, 64), (Emerald, 1, 1)),
            ((IronIngot, 24, 32), (Emerald, 1, 1)),
            ((Diamond, 6, 10), (Emerald, 1, 1)),
            ((Emerald, 6, 8), (IronPickaxe, 1, 1)),
            ((Emerald, 7, 9), (IronSword, 1, 1)),
            ((Emerald, 5, 7), (IronAxe, 1, 1)),
            ((Emerald, 10, 13), (DiamondSword, 1, 1)),
            ((Emerald, 12, 15), (DiamondPickaxe, 1, 1)),
        ],
        Profession::Butcher => &[
            ((Coal, 48, 64), (Emerald, 1, 1)),
            ((Porkchop, 14, 18), (Emerald, 1, 1)),
            ((Beef, 14, 18), (Emerald, 1, 1)),
            ((Emerald, 1, 1), (CookedPorkchop, 5, 7)),
            ((Emerald, 1, 1), (CookedBeef, 5, 7)),
        ],
    }
}

/// A villager's offers: three or four of their profession's, always the same for them.
pub fn offers(trader: &Trader) -> Vec<Offer> {
    let pool = templates(trader.profession);
    let mut order: Vec<usize> = (0..pool.len()).collect();
    order.sort_by(|a, b| {
        rand01(trader.seed ^ (*a as u32 * 0x9e37)).total_cmp(&rand01(trader.seed ^ (*b as u32 * 0x9e37)))
    });
    let count = 3 + (rand01(trader.seed ^ 0x4242) * 2.0) as usize;
    let amount = |(item, least, most): (Item, u32, u32), salt: u32| {
        (item, (least + (rand01(trader.seed ^ salt) * (most - least + 1) as f32) as u32).min(most))
    };
    order
        .into_iter()
        .take(count.min(pool.len()))
        .map(|i| Offer { give: amount(pool[i].0, i as u32 * 31), get: amount(pool[i].1, i as u32 * 57 + 1) })
        .collect()
}

#[derive(Component)]
struct Board;

fn spawn_screen(mut commands: Commands) {
    let screen = ui::screen(&mut commands, DespawnOnExit(Mode::Trade), Color::srgba(0.0, 0.0, 0.0, 0.6));
    let panel = ui::panel(&mut commands, screen, 520.0);
    commands.entity(panel).insert(Board);
}

/// Redraws the offers whenever the player's pockets change.
fn refresh(
    mut commands: Commands,
    trader: Res<OpenTrader>,
    inventory: Res<Inventory>,
    icons: Res<ItemIcons>,
    board: Single<(Entity, Option<&Children>, Ref<Board>)>,
) {
    let (board, children, fresh) = *board;
    if !fresh.is_added() && !inventory.is_changed() {
        return;
    }
    for child in children.into_iter().flatten() {
        commands.entity(*child).despawn();
    }
    let dim = Color::srgba(1.0, 1.0, 1.0, 0.7);
    ui::title(&mut commands, board, &format!("Житель: {}", trader.0.profession.name().to_lowercase()), 30.0);
    ui::label(&mut commands, board, &format!("Изумрудов у вас: {}", inventory.count(Item::Emerald)), 16.0, dim);
    for offer in offers(&trader.0) {
        let row = ui::row(&mut commands, board);
        let stack = |commands: &mut Commands, (item, n): (Item, u32)| {
            commands.spawn((
                ImageNode::new(icons.get(item)),
                Node { width: px(32), height: px(32), ..default() },
                ChildOf(row),
            ));
            ui::label(commands, row, &format!("{} ×{n}", item.name()), 15.0, Color::WHITE);
        };
        stack(&mut commands, offer.give);
        ui::label(&mut commands, row, "→", 20.0, dim);
        stack(&mut commands, offer.get);
        commands.spawn((Node { flex_grow: 1.0, ..default() }, ChildOf(row)));
        if inventory.count(offer.give.0) >= offer.give.1 {
            let button = ui::button(&mut commands, row, "Обменять");
            commands.entity(button).insert(Node { width: px(120), ..default() }).observe(
                move |_: On<PointerClick>,
                      mut inventory: ResMut<Inventory>,
                      player: Query<&Transform, With<Player>>,
                      mut drops: MessageWriter<Drop>,
                      mut sounds: MessageWriter<PlaySound>| {
                    if !inventory.remove(offer.give.0, offer.give.1) {
                        return;
                    }
                    let (item, n) = offer.get;
                    let left = inventory.add_stack(Stack::new(item, n));
                    if left > 0
                        && let Ok(at) = player.single()
                    {
                        let stack = Stack::new(item, left);
                        drops.write(Drop { stack, at: at.translation + Vec3::Y, velocity: Vec3::Y, delay: 1.5 });
                    }
                    sounds.write(PlaySound::ui(Sfx::Pickup));
                },
            );
        }
    }
    ui::label(&mut commands, board, "Изумруды добывают в горах железной киркой. Esc — закрыть", 14.0, dim);
}

fn close(keys: Res<ButtonInput<KeyCode>>, mut mode: ResMut<NextState<Mode>>) {
    if keys.just_pressed(KeyCode::Escape) || keys.just_pressed(KeyCode::KeyE) {
        mode.set(Mode::Playing);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offers_are_steady_and_fair() {
        for profession in
            [Profession::Farmer, Profession::Librarian, Profession::Priest, Profession::Blacksmith, Profession::Butcher]
        {
            for seed in [1, 99, 4242] {
                let trader = Trader { profession, seed };
                let a = offers(&trader);
                assert_eq!(a, offers(&trader));
                assert!((3..=4).contains(&a.len()));
                for offer in &a {
                    assert!(offer.give.1 > 0 && offer.get.1 > 0);
                    assert!(offer.give.0 == Item::Emerald || offer.get.0 == Item::Emerald);
                }
            }
        }
    }
}
