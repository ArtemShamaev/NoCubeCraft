//! The parts of the console that need no world: numbers, coordinates and names.

use bevy::prelude::*;

use crate::{
    items::{Item, snake_case},
    mobs::MobKind,
    terrain::{CELL, Material},
};

/// A `fill` bigger than this many cubic metres is refused.
pub const MAX_FILL: i64 = 32_768;
/// A guest's edits travel over the network, so theirs stay small.
pub const MAX_GUEST_FILL: i64 = 512;
/// Coordinates further out than this are typos.
const LIMIT: f32 = 1_000_000.0;
/// Cells (25 cm) along one side of a metre-sized block.
pub const PER_METRE: i32 = (1.0 / CELL) as i32;

/// `12.5`, `~` (here) or `~-3` (three metres off from here).
pub fn coord(word: &str, here: f32) -> Option<f32> {
    let value = match word.strip_prefix('~') {
        Some("") => here,
        Some(offset) => here + offset.parse::<f32>().ok()?,
        None => word.parse::<f32>().ok()?,
    };
    (value.is_finite() && value.abs() <= LIMIT).then_some(value)
}

/// Three coordinates relative to `here`.
pub fn point(words: &[&str], here: Vec3) -> Option<Vec3> {
    let [x, y, z] = words else { return None };
    Some(Vec3::new(coord(x, here.x)?, coord(y, here.y)?, coord(z, here.z)?))
}

/// The metre-sized block a point is in.
pub fn metre_block(p: Vec3) -> IVec3 {
    p.floor().as_ivec3()
}

/// Cubic metres between two corners, both included.
pub fn volume(a: IVec3, b: IVec3) -> i64 {
    let size = (a.max(b) - a.min(b) + IVec3::ONE).as_i64vec3();
    size.x * size.y * size.z
}

/// Every 25 cm cell of the metre-sized blocks between two corners.
pub fn cells(a: IVec3, b: IVec3) -> impl Iterator<Item = IVec3> {
    let (lo, hi) = (a.min(b) * PER_METRE, (a.max(b) + IVec3::ONE) * PER_METRE);
    (lo.x..hi.x).flat_map(move |x| (lo.y..hi.y).flat_map(move |y| (lo.z..hi.z).map(move |z| IVec3::new(x, y, z))))
}

/// A time of day: a word, or a number from 0 to 1.
pub fn time_of_day(word: &str) -> Option<f32> {
    match word {
        "day" | "день" => Some(0.08),
        "noon" | "полдень" => Some(0.25),
        "night" | "ночь" => Some(0.6),
        "midnight" | "полночь" => Some(0.75),
        number => number.parse().ok().filter(|t| (0.0..=1.0).contains(t)),
    }
}

pub fn on_off(word: &str) -> Option<bool> {
    match word {
        "on" | "true" | "вкл" | "да" => Some(true),
        "off" | "false" | "выкл" | "нет" => Some(false),
        _ => None,
    }
}

/// Something with a console id and a Russian name.
pub struct Entry<T> {
    pub value: T,
    pub id: String,
    pub name: String,
}

/// Lower case, with underscores and runs of blanks as single spaces.
fn plain(text: &str) -> String {
    text.to_lowercase().replace('_', " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn items() -> Vec<Entry<Item>> {
    Item::ALL.iter().map(|&i| Entry { value: i, id: i.id(), name: i.name().to_lowercase() }).collect()
}

pub fn mobs() -> Vec<Entry<MobKind>> {
    MobKind::ALL.iter().map(|&k| Entry { value: k, id: snake_case(&format!("{k:?}")), name: String::new() }).collect()
}

pub fn blocks() -> Vec<Entry<Material>> {
    const NAMES: [&str; 28] = [
        "воздух",
        "трава",
        "земля",
        "камень",
        "песок",
        "угольная руда",
        "железная руда",
        "доски",
        "бревно",
        "листва",
        "снег",
        "каменный кирпич",
        "алмазная руда",
        "песчаник",
        "гравий",
        "глина",
        "лёд",
        "кактус",
        "скоба",
        "активатор",
        "незерак",
        "светокамень",
        "обсидиан",
        "тайник",
        "песок душ",
        "бедрок",
        "изумрудная руда",
        "булыжник",
    ];
    Material::ALL
        .iter()
        .zip(NAMES)
        .map(|(&m, name)| Entry { value: m, id: snake_case(&format!("{m:?}")), name: name.into() })
        .collect()
}

pub enum Found<T> {
    One(T),
    /// Several names start like that.
    Many(Vec<String>),
    None,
}

/// An exact id or name wins; otherwise a prefix that fits only one entry.
pub fn find<T: Copy>(entries: &[Entry<T>], query: &str) -> Found<T> {
    let query = plain(query);
    if query.is_empty() {
        return Found::None;
    }
    let is = |e: &Entry<T>, fits: fn(&str, &str) -> bool| fits(&plain(&e.id), &query) || fits(&plain(&e.name), &query);
    if let Some(e) = entries.iter().find(|e| is(e, |name, q| name == q)) {
        return Found::One(e.value);
    }
    let fits: Vec<_> = entries.iter().filter(|e| is(e, |name, q| name.starts_with(q))).collect();
    match fits.as_slice() {
        [] => Found::None,
        [only] => Found::One(only.value),
        many => {
            Found::Many(many.iter().map(|e| if e.name.is_empty() { e.id.clone() } else { e.name.clone() }).collect())
        }
    }
}

/// Splits `алмазная кирка 12` into the name and the count.
pub fn name_and_count<'a>(words: &[&'a str]) -> (String, Option<&'a str>) {
    match words {
        [name @ .., count] if !name.is_empty() && count.chars().all(|c| c.is_ascii_digit()) => {
            (name.join(" "), Some(count))
        }
        _ => (words.join(" "), None),
    }
}

/// A few names for a message, with the rest counted.
pub fn trimmed(names: &[String], shown: usize) -> String {
    let mut text = names.iter().take(shown).cloned().collect::<Vec<_>>().join(", ");
    if names.len() > shown {
        text += &format!(" … (ещё {})", names.len() - shown);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coordinates_can_be_relative() {
        assert_eq!(coord("12.5", 3.0), Some(12.5));
        assert_eq!(coord("~", 3.0), Some(3.0));
        assert_eq!(coord("~5", 3.0), Some(8.0));
        assert_eq!(coord("~-2.5", 3.0), Some(0.5));
        assert_eq!(coord("~x", 3.0), None);
        assert_eq!(coord("1e9", 0.0), None);
        let here = Vec3::new(1.0, 2.0, 3.0);
        assert_eq!(point(&["~", "~10", "-4"], here), Some(Vec3::new(1.0, 12.0, -4.0)));
        assert_eq!(point(&["~", "~10"], here), None);
    }

    #[test]
    fn russian_names_with_spaces_and_prefixes_work() {
        let items = items();
        assert!(matches!(find(&items, "алмазная кирка"), Found::One(Item::DiamondPickaxe)));
        assert!(matches!(find(&items, "Алмазная   Кирка"), Found::One(Item::DiamondPickaxe)));
        assert!(matches!(find(&items, "diamond_pickaxe"), Found::One(Item::DiamondPickaxe)));
        assert!(matches!(find(&items, "diamond pickaxe"), Found::One(Item::DiamondPickaxe)));
        assert!(matches!(find(&items, "алмазная к"), Found::One(Item::DiamondPickaxe)));
        // The whole name wins over longer names that start with it.
        assert!(matches!(find(&items, "stone"), Found::One(Item::Stone)));
        assert!(matches!(find(&items, "камень"), Found::One(Item::Stone)));
        assert!(matches!(find(&items, "алм"), Found::Many(_)));
        assert!(matches!(find(&items, "нет такого"), Found::None));
        assert!(matches!(find(&items, ""), Found::None));
    }

    #[test]
    fn a_count_is_split_off_the_name() {
        assert_eq!(name_and_count(&["алмазная", "кирка", "3"]), ("алмазная кирка".into(), Some("3")));
        assert_eq!(name_and_count(&["алмазная", "кирка"]), ("алмазная кирка".into(), None));
        assert_eq!(name_and_count(&["5"]), ("5".into(), None));
    }

    #[test]
    fn materials_have_names_in_both_languages() {
        let blocks = blocks();
        assert!(matches!(find(&blocks, "air"), Found::One(Material::Air)));
        assert!(matches!(find(&blocks, "воздух"), Found::One(Material::Air)));
        assert!(matches!(find(&blocks, "coal_ore"), Found::One(Material::CoalOre)));
        assert!(matches!(find(&blocks, "булыжник"), Found::One(Material::Cobblestone)));
    }

    #[test]
    fn fill_volume_counts_both_corners() {
        assert_eq!(volume(IVec3::ZERO, IVec3::ZERO), 1);
        assert_eq!(volume(IVec3::new(3, 3, 3), IVec3::ZERO), 64);
        assert!(volume(IVec3::ZERO, IVec3::new(31, 31, 31)) <= MAX_FILL);
        assert!(volume(IVec3::ZERO, IVec3::new(32, 31, 31)) > MAX_FILL);
        // Corners far apart must not overflow.
        assert!(volume(IVec3::splat(-1_000_000), IVec3::splat(1_000_000)) > MAX_FILL);
    }

    #[test]
    fn a_metre_is_four_cells_each_way() {
        assert_eq!(cells(IVec3::ZERO, IVec3::ZERO).count(), 64);
        assert_eq!(cells(IVec3::new(1, 0, 0), IVec3::ZERO).count(), 128);
        assert_eq!(metre_block(Vec3::new(-0.5, 1.9, 2.0)), IVec3::new(-1, 1, 2));
    }

    #[test]
    fn times_are_words_or_fractions() {
        assert_eq!(time_of_day("night"), Some(0.6));
        assert_eq!(time_of_day("0.3"), Some(0.3));
        assert_eq!(time_of_day("1.5"), None);
        assert_eq!(on_off("on"), Some(true));
        assert_eq!(on_off("выкл"), Some(false));
        assert_eq!(on_off("x"), None);
    }
}
