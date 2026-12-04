//! Hints along the way, one goal at a time, from the first log to the Ender dragon.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{
    AppState,
    containers::OpenContainer,
    end::{EndPortal, PortalKind},
    hud::Toast,
    items::{Inventory, Item},
    player::Player,
    portals::Portal,
    save::LoadWorld,
    sound::{PlaySound, Sfx},
    terrain::{Terrain, is_end, is_nether},
};

pub struct GoalsPlugin;

impl Plugin for GoalsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::Game), spawn.after(LoadWorld))
            .add_systems(Update, (advance, show_goal).chain().run_if(in_state(AppState::Game)));
    }
}

/// How far along the player is; saved with the world.
#[derive(Resource, Default, Clone, Copy, Serialize, Deserialize)]
pub struct Goals {
    pub stage: usize,
}

/// What a goal's check can look at.
struct Facts<'a> {
    inventory: &'a Inventory,
    position: Vec3,
    /// Working at a crafting table (any, even a village's).
    table: bool,
    portal: bool,
    /// Inside the walls of a stronghold.
    stronghold: bool,
    /// An End portal stands open.
    end_portal: bool,
    /// The way back from the End is open: the dragon is dead.
    dragon_dead: bool,
}

impl Facts<'_> {
    fn has(&self, items: &[Item]) -> bool {
        items.iter().any(|i| self.inventory.count(*i) > 0)
    }

    fn pickaxe(&self, tier: u8) -> bool {
        self.inventory
            .slots
            .iter()
            .flatten()
            .filter_map(|s| s.item.tool())
            .any(|t| t.tier >= tier && t.kind == crate::items::ToolKind::Pickaxe)
    }
}

struct Goal {
    text: &'static str,
    done: fn(&Facts) -> bool,
}

const GOALS: [Goal; 17] = [
    Goal {
        text: "Добудьте бревно", done: |f| f.has(&[Item::Wood, Item::Planks, Item::CraftingTable]) || f.table
    },
    Goal {
        text: "Сделайте верстак из досок, поставьте его и откройте", done: |f| f.table
    },
    Goal { text: "Сделайте каменную кирку из булыжника", done: |f| f.pickaxe(1) },
    Goal {
        text: "Выплавьте железо: руда и уголь в печь", done: |f| f.has(&[Item::IronIngot]) || f.pickaxe(2)
    },
    Goal {
        text: "Найдите алмаз, глубоко под землёй", done: |f| f.has(&[Item::Diamond]) || f.pickaxe(3)
    },
    Goal { text: "Сделайте алмазную кирку", done: |f| f.pickaxe(3) },
    Goal {
        text: "Добудьте обсидиан: он лежит глубже алмазов", done: |f| f.has(&[Item::Obsidian]) || f.portal
    },
    Goal {
        text: "Постройте рамку из обсидиана и зажгите её огнивом (железо и кремень)",
        done: |f| f.portal || is_nether(f.position),
    },
    Goal { text: "Пройдите через портал в Незер", done: |f| is_nether(f.position) },
    Goal {
        text: "Добудьте светокамень с потолка Незера", done: |f| f.has(&[Item::Glowstone])
    },
    Goal {
        text: "Добудьте огненный порошок: убейте блейза, стержень разотрите в верстаке",
        done: |f| f.has(&[Item::BlazePowder, Item::EyeOfEnder]),
    },
    Goal {
        text: "Добудьте жемчуг Края: он выпадает из эндермена, чаще всего их видно ночью",
        done: |f| f.has(&[Item::EnderPearl, Item::EyeOfEnder]),
    },
    Goal { text: "Сделайте око Края: жемчуг и огненный порошок", done: |f| f.has(&[Item::EyeOfEnder]) },
    Goal {
        text: "Найдите крепость: бросайте око правой кнопкой, оно летит к ней (команда locate stronghold)",
        done: |f| f.stronghold || f.end_portal || is_end(f.position),
    },
    Goal {
        text: "Вставьте по оку в двенадцать рамок портала",
        done: |f| f.end_portal || is_end(f.position),
    },
    Goal { text: "Шагните в портал и попадите в Край", done: |f| is_end(f.position) },
    Goal {
        text: "Разрушьте кристаллы на башнях и победите дракона Края", done: |f| f.dragon_dead
    },
];

#[derive(Component)]
struct GoalText;

fn spawn(mut commands: Commands) {
    commands.spawn((
        GoalText,
        DespawnOnExit(AppState::Game),
        Text::default(),
        TextFont { font_size: FontSize::Px(16.0), ..default() },
        TextLayout::justify(Justify::Right),
        TextColor(Color::srgba(1.0, 0.95, 0.8, 0.9)),
        TextShadow { offset: Vec2::splat(1.5), color: Color::srgba(0.0, 0.0, 0.0, 0.6) },
        Node { position_type: PositionType::Absolute, right: px(14), top: px(10), max_width: px(380), ..default() },
        Pickable::IGNORE,
    ));
}

fn advance(
    mut goals: ResMut<Goals>,
    inventory: Res<Inventory>,
    mut toast: ResMut<Toast>,
    mut sounds: MessageWriter<PlaySound>,
    player: Single<&Transform, With<Player>>,
    open: Res<OpenContainer>,
    portals: Query<(), With<Portal>>,
    end_portals: Query<&EndPortal>,
    terrain: Res<Terrain>,
) {
    let facts = Facts {
        inventory: &inventory,
        position: player.translation,
        table: *open == OpenContainer::Workbench,
        portal: !portals.is_empty(),
        stronghold: player.translation.y < 20.0
            && terrain.strongholds_near(player.translation.xz(), player.translation.xz()).iter().any(|s| {
                let p = player.translation.floor().as_ivec3();
                p.cmpge(s.bounds.0).all() && p.cmplt(s.bounds.1).all()
            }),
        end_portal: end_portals.iter().any(|p| p.kind == PortalKind::Stronghold),
        dragon_dead: end_portals.iter().any(|p| p.kind == PortalKind::Exit),
    };
    while let Some(goal) = GOALS.get(goals.stage).filter(|g| (g.done)(&facts)) {
        goals.stage += 1;
        toast.show(format!("Цель выполнена: {}", goal.text));
        sounds.write(PlaySound::ui(Sfx::Page));
    }
}

fn show_goal(goals: Res<Goals>, mut text: Single<&mut Text, With<GoalText>>) {
    let line = match GOALS.get(goals.stage) {
        Some(goal) => format!("Цель {}/{}: {}", goals.stage + 1, GOALS.len(), goal.text),
        None => String::new(),
    };
    if text.0 != line {
        text.0 = line;
    }
}
