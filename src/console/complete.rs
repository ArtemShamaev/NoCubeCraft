//! Tab completion: the command, then its arguments.

use super::{
    commands::{self, COMMANDS, LOCATE, PLACES},
    parse::{self, trimmed},
};

/// What kind of word comes next.
enum Arg {
    /// One of a few fixed words.
    Words(&'static [&'static str]),
    Commands,
    /// Names that may hold spaces, so they take the rest of the line.
    Items,
    Blocks,
    /// Creature names, and for `kill` the groups too.
    Mobs {
        groups: bool,
    },
    /// Nothing to suggest.
    Free,
}

const TIMES: &[&str] = &["day", "noon", "night", "midnight"];
const SWITCH: &[&str] = &["on", "off"];
const HERE: &[&str] = &["~"];

/// What the word after `done` (the finished words of the line) should be.
fn next(done: &[&str]) -> Arg {
    let [command, args @ ..] = done else { return Arg::Commands };
    match (commands::canonical(command), args.len()) {
        ("gamemode", 0) => Arg::Words(&["creative", "survival"]),
        ("give", 0) => Arg::Items,
        ("time", 0) => Arg::Words(&["set", "add", "stop", "run"]),
        ("time", 1) if args[0] == "set" => Arg::Words(TIMES),
        ("tp", 0) => Arg::Words(PLACES),
        ("tp", 1 | 2) => Arg::Words(HERE),
        ("setblock", 0..=2) | ("fill", 0..=5) => Arg::Words(HERE),
        ("setblock", 3) | ("fill", 6) => Arg::Blocks,
        ("summon", 0) => Arg::Mobs { groups: false },
        ("kill", 0) => Arg::Mobs { groups: true },
        ("locate", 0) => Arg::Words(LOCATE),
        ("gamerule", 0) => Arg::Words(&["keepInventory", "mobSpawning"]),
        ("gamerule", 1) => Arg::Words(&["true", "false"]),
        ("difficulty", 0) => Arg::Words(&["peaceful", "normal"]),
        ("fly" | "god", 0) => Arg::Words(SWITCH),
        ("help", 0) => Arg::Commands,
        _ => Arg::Free,
    }
}

/// Where in the line the word being completed starts, and what could stand there.
pub struct Completion {
    pub start: usize,
    pub candidates: Vec<String>,
}

pub fn complete(line: &str) -> Completion {
    let slash = line.len() - line.trim_start_matches('/').len();
    let finished = line.ends_with(char::is_whitespace);
    let words: Vec<&str> = line[slash..].split_whitespace().collect();
    let offset = |word: &str| word.as_ptr() as usize - line.as_ptr() as usize;
    // The words that are done, and where the one being typed starts.
    let (done, mut start) = match words.split_last() {
        Some((last, done)) if !finished => (done, offset(last)),
        _ => (words.as_slice(), line.len()),
    };
    let mut done = done;
    // A name may hold spaces: from its first word on, the rest of the line is the name.
    if let Some(n) = (1..=done.len()).find(|&n| matches!(next(&done[..n]), Arg::Items | Arg::Blocks)) {
        start = words.get(n).map_or(line.len(), |word| offset(word));
        done = &done[..n];
    }
    let partial = &line[start..];
    let words = done;
    let command_names = || COMMANDS.iter().map(|(name, _)| name.to_string()).collect();
    let mut candidates: Vec<String> = match next(words) {
        Arg::Commands => command_names(),
        Arg::Words(list) => list.iter().map(|w| w.to_string()).collect(),
        Arg::Items => names(&parse::items(), partial),
        Arg::Blocks => names(&parse::blocks(), partial),
        Arg::Mobs { groups } => {
            let mut all = names(&parse::mobs(), partial);
            if groups {
                all.extend(["mobs".to_string(), "all".to_string()]);
            }
            all
        }
        Arg::Free => Vec::new(),
    };
    let wanted = partial.to_lowercase();
    candidates.retain(|c| c.to_lowercase().starts_with(&wanted));
    candidates.sort();
    candidates.dedup();
    Completion { start, candidates }
}

/// Ids, or Russian names for someone typing in Russian.
fn names<T>(entries: &[parse::Entry<T>], partial: &str) -> Vec<String> {
    if partial.chars().next().is_some_and(|c| !c.is_ascii()) {
        entries.iter().filter(|e| !e.name.is_empty()).map(|e| e.name.clone()).collect()
    } else {
        entries.iter().map(|e| e.id.clone()).collect()
    }
}

/// The longest start shared by all, ignoring case; the first one's spelling.
pub fn common_prefix(candidates: &[String]) -> String {
    let Some(first) = candidates.first() else { return String::new() };
    let mut len = first.chars().count();
    for other in &candidates[1..] {
        let shared =
            first.chars().zip(other.chars()).take_while(|(a, b)| a.to_lowercase().eq(b.to_lowercase())).count();
        len = len.min(shared);
    }
    first.chars().take(len).collect()
}

/// Tab pressed repeatedly on one line.
#[derive(Default)]
pub struct Tab {
    /// The line as Tab left it, with what could stand at `start`.
    cycle: Option<(String, usize, Vec<String>, usize)>,
}

/// What a press of Tab does to the line.
pub struct Pressed {
    pub line: String,
    /// Candidates to list, when there are several.
    pub listing: Option<String>,
}

impl Tab {
    pub fn press(&mut self, line: &str) -> Option<Pressed> {
        if let Some((last, start, candidates, index)) = &mut self.cycle
            && last == line
        {
            let line = format!("{}{}", &line[..*start], candidates[*index]);
            *index = (*index + 1) % candidates.len();
            *last = line.clone();
            return Some(Pressed { line, listing: None });
        }
        self.cycle = None;
        let Completion { start, candidates } = complete(line);
        match candidates.as_slice() {
            [] => None,
            [only] => Some(Pressed { line: format!("{}{only} ", &line[..start]), listing: None }),
            _ => {
                let common = common_prefix(&candidates);
                let line = format!("{}{common}", &line[..start]);
                let listing = trimmed(&candidates, 12);
                self.cycle = Some((line.clone(), start, candidates, 0));
                Some(Pressed { line, listing: Some(listing) })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(tab: &mut Tab, line: &str) -> String {
        tab.press(line).map_or(line.to_string(), |p| p.line)
    }

    #[test]
    fn a_unique_command_completes_with_a_space() {
        assert_eq!(press(&mut Tab::default(), "gamer"), "gamerule ");
        assert_eq!(press(&mut Tab::default(), "/gamer"), "/gamerule ");
        assert_eq!(press(&mut Tab::default(), "nothing"), "nothing");
    }

    #[test]
    fn an_ambiguous_one_completes_the_shared_start_and_lists_the_rest() {
        let mut tab = Tab::default();
        let first = tab.press("g").unwrap();
        assert_eq!(first.line, "g");
        assert!(first.listing.unwrap().contains("give"));
        let mut tab = Tab::default();
        let first = tab.press("gam").unwrap();
        assert_eq!(first.line, "game");
        assert!(first.listing.unwrap().contains("gamerule"));
    }

    #[test]
    fn arguments_complete_too() {
        assert_eq!(press(&mut Tab::default(), "gamemode su"), "gamemode survival ");
        assert_eq!(press(&mut Tab::default(), "time set mid"), "time set midnight ");
        assert_eq!(press(&mut Tab::default(), "summon creep"), "summon creeper ");
        assert_eq!(press(&mut Tab::default(), "give diamond_pick"), "give diamond_pickaxe ");
        assert_eq!(press(&mut Tab::default(), "give алмазная к"), "give алмазная кирка ");
        assert_eq!(press(&mut Tab::default(), "gamerule keep"), "gamerule keepInventory ");
        assert_eq!(press(&mut Tab::default(), "gamerule keepInventory t"), "gamerule keepInventory true ");
        assert_eq!(press(&mut Tab::default(), "setblock ~ ~ ~ cobbl"), "setblock ~ ~ ~ cobblestone ");
        assert_eq!(press(&mut Tab::default(), "tp vil"), "tp village ");
        assert_eq!(press(&mut Tab::default(), "kill mo"), "kill mobs ");
    }

    #[test]
    fn repeated_tabs_cycle_through_the_candidates() {
        let mut tab = Tab::default();
        let mut line = press(&mut tab, "time ");
        assert_eq!(line, "time ");
        let mut seen = Vec::new();
        for _ in 0..5 {
            line = press(&mut tab, &line);
            seen.push(line.clone());
        }
        assert_eq!(seen, ["time add", "time run", "time set", "time stop", "time add"]);
        // Typing something else starts over.
        assert_eq!(press(&mut tab, "time st"), "time stop ");
    }

    #[test]
    fn the_shared_start_ignores_case() {
        let both = ["Камень".to_string(), "камера".to_string()];
        assert_eq!(common_prefix(&both), "Каме");
        assert_eq!(common_prefix(&[]), "");
    }
}
