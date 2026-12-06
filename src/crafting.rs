//! Recipes in the spirit of Minecraft: patterns laid out on a 2×2 or 3×3 grid, smelting and fuel.

use crate::{items::Item, terrain::CELL};

/// A block item in the inventory is one voxel; recipes use cubic metres.
pub const CUBIC_METRE: u32 = (1.0 / CELL) as u32 * (1.0 / CELL) as u32 * (1.0 / CELL) as u32;

pub fn units(item: Item) -> u32 {
    if item.material().is_some() { CUBIC_METRE } else { 1 }
}

pub enum Pattern {
    /// Rows of symbols; a space is an empty cell. The layout may sit anywhere on the grid,
    /// and may be mirrored left to right.
    Shaped(&'static [&'static str], &'static [(char, Item)]),
    /// These items in any cells, one each.
    Shapeless(&'static [Item]),
}

pub struct Recipe {
    pub output: Item,
    pub count: u32,
    pub pattern: Pattern,
}

const fn shaped(output: Item, count: u32, rows: &'static [&'static str], key: &'static [(char, Item)]) -> Recipe {
    Recipe { output, count, pattern: Pattern::Shaped(rows, key) }
}

const fn shapeless(output: Item, count: u32, items: &'static [Item]) -> Recipe {
    Recipe { output, count, pattern: Pattern::Shapeless(items) }
}

use Item::*;

const P: (char, Item) = ('P', Planks);
const S: (char, Item) = ('|', Stick);

/// Tools of one tier: pickaxe, axe, shovel and sword with heads of material `$m`.
macro_rules! tools {
    ($m:expr, $pick:expr, $axe:expr, $shovel:expr, $sword:expr) => {
        [
            shaped($pick, 1, &["MMM", " | ", " | "], &[('M', $m), S]),
            shaped($axe, 1, &["MM", "M|", " |"], &[('M', $m), S]),
            shaped($shovel, 1, &["M", "|", "|"], &[('M', $m), S]),
            shaped($sword, 1, &["M", "M", "|"], &[('M', $m), S]),
        ]
    };
}

const WOOD_TOOLS: [Recipe; 4] = tools!(Planks, WoodenPickaxe, WoodenAxe, WoodenShovel, WoodenSword);
const STONE_TOOLS: [Recipe; 4] = tools!(Cobblestone, StonePickaxe, StoneAxe, StoneShovel, StoneSword);
const IRON_TOOLS: [Recipe; 4] = tools!(IronIngot, IronPickaxe, IronAxe, IronShovel, IronSword);
const DIAMOND_TOOLS: [Recipe; 4] = tools!(Diamond, DiamondPickaxe, DiamondAxe, DiamondShovel, DiamondSword);

const BASICS: [Recipe; 22] = [
    shapeless(Planks, 4, &[Wood]),
    shaped(Stick, 4, &["P", "P"], &[P]),
    shaped(CraftingTable, 1, &["PP", "PP"], &[P]),
    shaped(Torch, 4, &["C", "|"], &[('C', Coal), S]),
    shaped(Torch, 4, &["C", "|"], &[('C', Charcoal), S]),
    shaped(Chest, 1, &["PPP", "P P", "PPP"], &[P]),
    shaped(Furnace, 1, &["SSS", "S S", "SSS"], &[('S', Cobblestone)]),
    shaped(Bed, 1, &["WWW", "PPP"], &[('W', Wool), P]),
    shaped(Bread, 1, &["WWW"], &[('W', Wheat)]),
    shaped(Bricks, 4, &["SS", "SS"], &[('S', Stone)]),
    shapeless(Seeds, 1, &[Wheat]),
    shaped(Sandstone, 4, &["SS", "SS"], &[('S', Sand)]),
    shapeless(Glue, 4, &[Clay, Wheat]),
    shaped(Brace, 4, &["|I|"], &[S, ('I', IronIngot)]),
    shaped(Activator, 1, &[" I ", "IDI", " I "], &[('I', IronIngot), ('D', Diamond)]),
    shapeless(Thread, 2, &[Wool]),
    shaped(Bow, 1, &[" |s", "| s", " |s"], &[S, ('s', Thread)]),
    shaped(Arrow, 4, &["F", "|", "f"], &[('F', Flint), S, ('f', Feather)]),
    shapeless(FlintAndSteel, 1, &[IronIngot, Flint]),
    shaped(Tnt, 1, &["GSG", "SGS", "GSG"], &[('G', Gunpowder), ('S', Sand)]),
    shaped(Cobblestone, 1, &["S"], &[('S', Stone)]),
    shapeless(BlazePowder, 2, &[BlazeRod]),
];

/// Seven iron ingots around a furnace: a nozzle, a tank and the fire to burn it.
const FLIGHT: [Recipe; 1] = [shaped(JetBooster, 1, &["III", "IFI", "I I"], &[('I', IronIngot), ('F', Furnace)])];

/// Gold and netherite: ingots from blocks and back, and the diamond tools upgraded at the grid.
const NETHER: [Recipe; 10] = [
    shaped(GoldBlock, 1, &["III", "III", "III"], &[('I', GoldIngot)]),
    shapeless(GoldIngot, 9, &[GoldBlock]),
    shapeless(
        NetheriteIngot,
        1,
        &[NetheriteScrap, NetheriteScrap, NetheriteScrap, NetheriteScrap, GoldIngot, GoldIngot, GoldIngot, GoldIngot],
    ),
    shaped(NetheriteBlock, 1, &["III", "III", "III"], &[('I', NetheriteIngot)]),
    shapeless(NetheriteIngot, 9, &[NetheriteBlock]),
    shapeless(NetheritePickaxe, 1, &[DiamondPickaxe, NetheriteIngot]),
    shapeless(NetheriteShovel, 1, &[DiamondShovel, NetheriteIngot]),
    shapeless(NetheriteAxe, 1, &[DiamondAxe, NetheriteIngot]),
    shapeless(NetheriteSword, 1, &[DiamondSword, NetheriteIngot]),
    shaped(BlackstoneBricks, 4, &["SS", "SS"], &[('S', Blackstone)]),
];

/// The way to the End.
const END: [Recipe; 1] = [shapeless(EyeOfEnder, 1, &[EnderPearl, BlazePowder])];

/// Every crafting recipe, in recipe-book order.
pub fn recipes() -> impl Iterator<Item = &'static Recipe> {
    BASICS
        .iter()
        .chain(&FLIGHT)
        .chain(&END)
        .chain(&NETHER)
        .chain(&WOOD_TOOLS)
        .chain(&STONE_TOOLS)
        .chain(&IRON_TOOLS)
        .chain(&DIAMOND_TOOLS)
}

impl Recipe {
    pub fn output_count(&self) -> u32 {
        self.count * units(self.output)
    }

    /// Edge of the smallest square grid it fits on.
    pub fn size(&self) -> usize {
        match &self.pattern {
            Pattern::Shaped(rows, _) => rows.len().max(rows.iter().map(|r| r.len()).max().unwrap_or(0)),
            Pattern::Shapeless(items) => {
                if items.len() <= 4 {
                    2
                } else {
                    3
                }
            }
        }
    }

    /// Items needed, one per used cell.
    pub fn ingredients(&self) -> Vec<Item> {
        match &self.pattern {
            Pattern::Shaped(rows, key) => rows.iter().flat_map(|r| r.chars()).filter_map(|c| lookup(key, c)).collect(),
            Pattern::Shapeless(items) => items.to_vec(),
        }
    }

    /// Where each ingredient goes on a grid `width` cells wide, from the top left.
    pub fn layout(&self, width: usize) -> Vec<Option<Item>> {
        let mut grid = vec![None; width * width];
        match &self.pattern {
            Pattern::Shaped(rows, key) => {
                for (y, row) in rows.iter().enumerate() {
                    for (x, c) in row.chars().enumerate() {
                        grid[x + y * width] = lookup(key, c);
                    }
                }
            }
            Pattern::Shapeless(items) => {
                for (cell, item) in grid.iter_mut().zip(items.iter()) {
                    *cell = Some(*item);
                }
            }
        }
        grid
    }

    fn matches(&self, grid: &[Option<Item>], width: usize) -> bool {
        match &self.pattern {
            Pattern::Shaped(rows, key) => {
                let Some((x0, y0, w, h)) = bounds(grid, width) else { return false };
                let pw = rows.iter().map(|r| r.len()).max().unwrap_or(0);
                if w != pw || h != rows.len() {
                    return false;
                }
                let fits = |mirror: bool| {
                    (0..h).all(|y| {
                        (0..w).all(|x| {
                            let px = if mirror { w - 1 - x } else { x };
                            let wanted = rows[y].chars().nth(px).and_then(|c| lookup(key, c));
                            grid[x0 + x + (y0 + y) * width] == wanted
                        })
                    })
                };
                fits(false) || fits(true)
            }
            Pattern::Shapeless(items) => {
                let mut have: Vec<Item> = grid.iter().flatten().copied().collect();
                if have.len() != items.len() {
                    return false;
                }
                items.iter().all(|item| match have.iter().position(|h| h == item) {
                    Some(i) => {
                        have.swap_remove(i);
                        true
                    }
                    None => false,
                })
            }
        }
    }
}

fn lookup(key: &[(char, Item)], c: char) -> Option<Item> {
    key.iter().find(|(k, _)| *k == c).map(|(_, item)| *item)
}

/// Smallest rectangle holding every filled cell: x, y, width, height.
fn bounds(grid: &[Option<Item>], width: usize) -> Option<(usize, usize, usize, usize)> {
    let filled: Vec<(usize, usize)> =
        grid.iter().enumerate().filter(|(_, c)| c.is_some()).map(|(i, _)| (i % width, i / width)).collect();
    let x0 = filled.iter().map(|p| p.0).min()?;
    let y0 = filled.iter().map(|p| p.1).min()?;
    let x1 = filled.iter().map(|p| p.0).max()?;
    let y1 = filled.iter().map(|p| p.1).max()?;
    Some((x0, y0, x1 - x0 + 1, y1 - y0 + 1))
}

/// The recipe laid out on a `width`×`width` grid, if any.
pub fn find(grid: &[Option<Item>], width: usize) -> Option<&'static Recipe> {
    recipes().find(|r| r.size() <= width && r.matches(grid, width))
}

/// What a furnace turns an item into.
pub fn smelt(item: Item) -> Option<Item> {
    match item {
        IronOre => Some(IronIngot),
        GoldOre => Some(GoldIngot),
        AncientDebris => Some(NetheriteScrap),
        Cobblestone => Some(Stone),
        Mutton => Some(CookedMutton),
        Beef => Some(CookedBeef),
        Porkchop => Some(CookedPorkchop),
        Chicken => Some(CookedChicken),
        Wood => Some(Charcoal),
        _ => None,
    }
}

/// How many items one piece of fuel smelts.
pub fn burn(item: Item) -> Option<f32> {
    match item {
        Coal | Charcoal => Some(8.0),
        Wood | Planks | CraftingTable | Chest => Some(1.5),
        Stick => Some(0.5),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shaped_recipes_match_anywhere_and_mirrored() {
        let (p, s, n) = (Some(Planks), Some(Stick), None);
        // A wooden axe on a 3×3 grid, mirrored.
        let axe = [p, p, n, s, p, n, s, n, n];
        assert_eq!(find(&axe, 3).map(|r| r.output), Some(WoodenAxe));
        // Sticks in the right column of a 2×2 grid.
        assert_eq!(find(&[n, p, n, p], 2).map(|r| (r.output, r.count)), Some((Stick, 4)));
        // A pickaxe needs the 3×3 grid of a crafting table.
        let pick = [p, p, p, n, s, n, n, s, n];
        assert_eq!(find(&pick, 3).map(|r| r.output), Some(WoodenPickaxe));
        assert!(find(&[p, p, n, n], 2).is_none());
    }

    #[test]
    fn layouts_match_their_recipe() {
        assert_eq!(find(&[None, None, Some(Wood), None], 2).map(|r| r.output), Some(Planks));
        for recipe in recipes() {
            let width = recipe.size().max(2);
            let found = find(&recipe.layout(width), width).expect("layout matches");
            assert_eq!((found.output, found.count), (recipe.output, recipe.count));
            assert_eq!(recipe.ingredients().len(), recipe.layout(width).iter().flatten().count());
        }
    }

    #[test]
    fn block_ingredients_and_outputs_use_voxel_counts() {
        assert_eq!(CUBIC_METRE, 64);
        assert_eq!(units(Wood), 64);
        assert_eq!(units(Stick), 1);
        let planks = recipes().find(|r| r.output == Planks).unwrap();
        assert_eq!(planks.output_count(), 256);
        let gold_block = recipes().find(|r| r.output == GoldBlock).unwrap();
        assert_eq!(gold_block.output_count(), 64);
    }

    #[test]
    fn debris_becomes_netherite_tools_and_gold_goes_both_ways() {
        let craft = |items: &[Item]| {
            let mut grid = vec![None; 9];
            for (cell, item) in grid.iter_mut().zip(items) {
                *cell = Some(*item);
            }
            find(&grid, 3).map(|r| (r.output, r.count))
        };
        let scrap = smelt(AncientDebris).expect("debris smelts");
        assert_eq!(scrap, NetheriteScrap);
        assert_eq!(smelt(GoldOre), Some(GoldIngot));
        let ingot = craft(&[scrap, scrap, scrap, scrap, GoldIngot, GoldIngot, GoldIngot, GoldIngot]);
        assert_eq!(ingot, Some((NetheriteIngot, 1)));
        assert_eq!(craft(&[DiamondPickaxe, NetheriteIngot]), Some((NetheritePickaxe, 1)));
        assert_eq!(craft(&[NetheriteIngot, DiamondSword]), Some((NetheriteSword, 1)));
        assert_eq!(craft(&[GoldIngot; 9]), Some((GoldBlock, 1)));
        assert_eq!(craft(&[GoldBlock]), Some((GoldIngot, 9)));
        assert_eq!(craft(&[NetheriteIngot; 9]), Some((NetheriteBlock, 1)));
    }

    #[test]
    fn every_tool_tier_is_craftable_and_ores_smelt() {
        for tool in [WoodenPickaxe, StoneSword, IronAxe, DiamondShovel] {
            assert!(recipes().any(|r| r.output == tool), "{tool:?}");
        }
        assert_eq!(smelt(IronOre), Some(IronIngot));
        assert!(burn(Coal).unwrap() > burn(Stick).unwrap());
    }
}
