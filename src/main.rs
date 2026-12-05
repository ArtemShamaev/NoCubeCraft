// No console window behind the game on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod archery;
mod avatars;
mod beds;
mod body;
mod building;
mod city;
mod console;
mod containers;
mod crafting;
mod credits;
#[cfg(debug_assertions)]
mod devtools;
mod dragon;
mod drops;
mod effects;
mod embedded;
mod end;
mod ender;
mod explosions;
mod falling;
mod flight;
mod bastions;
mod fortresses;
mod goals;
mod hands;
mod hud;
mod icons;
mod interaction;
mod inventory_ui;
mod items;
mod lobby;
mod menus;
mod mobs;
mod net;
mod player;
mod portals;
mod props;
mod rules;
mod save;
mod sculk;
mod settings;
mod shulkers;
mod sky;
mod sound;
mod spawners;
mod survival;
mod terrain;
mod trade;
mod ui;
mod villagers;
mod villages;
mod warden;
mod worlds;

use avian3d::prelude::*;
use bevy::{asset::io::AssetSourceId, prelude::*, window::ExitCondition};

/// Title screen or a world being played.
#[derive(States, Default, Debug, Clone, PartialEq, Eq, Hash)]
pub enum AppState {
    #[default]
    Menu,
    Game,
}

#[derive(SubStates, Default, Debug, Clone, PartialEq, Eq, Hash)]
#[source(AppState = AppState::Menu)]
pub enum MenuPage {
    #[default]
    Main,
    Worlds,
    Create,
    Settings,
    Credits,
    Join,
}

/// What the player is doing in the game; decides which input is live.
#[derive(SubStates, Default, Debug, Clone, PartialEq, Eq, Hash)]
#[source(AppState = AppState::Game)]
pub enum Mode {
    #[default]
    Playing,
    Inventory,
    Paused,
    Settings,
    Dead,
    Console,
    /// In bed, waiting for everyone else to lie down too.
    Sleeping,
    /// Trading with a villager.
    Trade,
}

/// Creative mode: flying, endless blocks, instant digging, no harm.
#[derive(Resource, Default)]
pub struct Creative(pub bool);

fn main() {
    // Debug screenshots render into an image, with no window on anyone's screen (devtools).
    let headless = cfg!(debug_assertions) && std::env::var_os("NOCUBECRAFT_OPEN").is_some();
    let mut app = App::new();
    app.register_asset_source(AssetSourceId::Default, embedded::source())
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: (!headless).then(|| Window { title: "NoCubeCraft".into(), ..default() }),
                exit_condition: if headless { ExitCondition::DontExit } else { ExitCondition::OnAllClosed },
                ..default()
            }),
            PhysicsPlugins::default(),
        ))
        .init_state::<AppState>()
        .add_sub_state::<MenuPage>()
        .add_sub_state::<Mode>()
        .init_resource::<Creative>()
        .init_resource::<rules::Rules>()
        // Networking first: the others register what they send over it.
        .add_plugins(net::NetPlugin)
        .add_plugins((
            terrain::TerrainPlugin,
            body::BodyPlugin,
            player::PlayerPlugin,
            props::PropsPlugin,
            save::SavePlugin,
            interaction::InteractionPlugin,
            survival::SurvivalPlugin,
            mobs::MobsPlugin,
            sky::SkyPlugin,
            icons::IconsPlugin,
            hud::HudPlugin,
            inventory_ui::InventoryUiPlugin,
            menus::MenusPlugin,
        ))
        .add_plugins((
            ui::UiPlugin,
            settings::SettingsPlugin,
            console::ConsolePlugin,
            containers::ContainersPlugin,
            effects::EffectsPlugin,
            falling::FallingPlugin,
            hands::HandsPlugin,
            sound::SoundPlugin,
            archery::ArcheryPlugin,
            goals::GoalsPlugin,
            credits::CreditsPlugin,
            drops::DropsPlugin,
            lobby::LobbyPlugin,
            avatars::AvatarsPlugin,
            beds::BedsPlugin,
        ))
        .add_plugins((
            villages::VillagesPlugin,
            bastions::BastionsPlugin,
            fortresses::FortressesPlugin,
            villagers::VillagersPlugin,
            trade::TradePlugin,
            portals::PortalsPlugin,
            explosions::ExplosionsPlugin,
            flight::FlightPlugin,
            city::CityPlugin,
            sculk::SculkPlugin,
            warden::WardenPlugin,
            end::EndPlugin,
            ender::EnderPlugin,
            dragon::DragonPlugin,
            shulkers::ShulkersPlugin,
        ))
        .add_plugins(spawners::SpawnersPlugin);
    #[cfg(debug_assertions)]
    app.add_plugins(devtools::DevtoolsPlugin);
    app.run();
}
