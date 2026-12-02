use super::monarch_client;
use super::monarchgame::MonarchGame;
use anyhow::Result;
use sqlx::SqlitePool;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use tracing::{debug, error, info, warn};

use super::monarch_client::MonarchClient;
use super::steam_client::SteamClient;
use super::stores::{SearchFilter, StoreType};
use crate::monarch_games::egs_client::EgsClient;
use crate::monarch_games::games::GameType;
use crate::monarch_games::steam_client;
use crate::monarch_games::stores::DownloadOptions;
use crate::monarch_games::updates::{GameUpdateCheck, MonarchGameUpdate};
use crate::monarch_library::{self, library};
use crate::monarch_utils::api::{self, SearchSuggestion};
use crate::monarch_utils::monarch_fs;
use crate::monarch_utils::monarch_fs::path_exists;
use crate::monarch_utils::monarch_game_downloader::MonarchDownloader;
use crate::monarch_utils::monarch_settings::Settings;
use crate::monarch_utils::monarch_state::MonarchState;
use crate::monarch_utils::monarch_vdf::ProtonVersion;
use monarch_egs::SupportedPlatforms;

#[cfg(target_os = "linux")]
use super::linux::steam;
#[cfg(target_os = "linux")]
use super::linux::umu;
#[cfg(target_os = "macos")]
use super::macos::steam;
#[cfg(target_os = "linux")]
use crate::monarch_utils::monarch_vdf::get_proton_versions;

/*
---------- General game related functions ----------
*/

/// Search for games on Monarch, currently only support Steam search
pub async fn search_games(
    settings_handle: Arc<RwLock<Settings>>,
    name: String,
    filter: SearchFilter,
) -> Vec<MonarchGame> {
    if filter.monarch {
        let client = MonarchClient::new();
        return match client
            .search_games(settings_handle.clone(), &name, &filter)
            .await {
                Ok(games) => games,
                Err(e) => {
                    error!(
                        "monarch_games::commands::refresh_library() -> {}",
                        e.chain().map(|e| e.to_string()).collect::<String>()
                    );
                    vec![]
                }
            }
    }

    let mut games: Vec<MonarchGame> = Vec::new();

    if filter.steam_powered {
        let client = SteamClient::new();
        if let Ok(mut steam_games) = client
            .search_games(settings_handle.clone(), &name, &filter)
            .await {
                games.append(&mut steam_games);
        }
    }

    if filter.egs {
        let client = EgsClient::new();
        if let Ok(mut egs_games) = client
            .search_games(settings_handle, &name, &filter)
            .await {
                games.append(&mut egs_games);
        }
    }

    games
}

/// Query the top search suggestions/autocomplete entries from
/// monarch-launcher.com. Returns at most `limit` suggestions, in the order
/// the API ranked them (best match first).
pub async fn search_suggestions(name: String) -> Vec<SearchSuggestion> {
    match api::search_suggestion(&name).await {
        Ok(suggestions) => {
            suggestions
        }
        Err(e) => {
            error!(
                "monarch_games::commands::search_suggestions() -> {}",
                e.chain().map(|e| e.to_string()).collect::<String>()
            );
            vec![]
        }
    }
}

/// Fetches the storefronts a game is available at from monarch-launcher.com
/// and updates the game handle with the result. On failure the stores already
/// present on the game are kept.
pub async fn get_game_stores(game_handle: Arc<RwLock<MonarchGame>>) {
    // Clone the game to hold across .awaits
    let game_clone: MonarchGame = match game_handle.read() {
        Ok(game) => game.clone(),
        Err(e) => {
            error!("monarch_games::commands::get_game_stores() Failed to acquire read lock on game_handle! | Err: {e}");
            return;
        }
    };

    match api::get_stores(&game_clone.id).await {
        Ok(stores) => {
            match game_handle.write() {
                Ok(mut game) => {
                    game.stores = stores;
                }
                Err(e) => {
                    error!("monarch_games::commands::get_game_stores() Failed to acquire write lock on game_handle! | Err: {e}");
                }
            }
        }
        Err(e) => {
            error!(
                "monarch_games::commands::get_game_stores() -> {}",
                e.chain().map(|e| e.to_string()).collect::<String>()
            );
        }
    }
}

/// Manually refreshes the entire Monarch library, currently only supports Steam & Epic Games (kinda) still WIP
pub async fn refresh_library(state_handle: Arc<RwLock<MonarchState>>) -> Result<(), String> {
    if let Err(e) = monarch_client::refresh_library(state_handle).await {
        error!(
            "monarch_games::commands::refresh_library() -> {}",
            e.chain().map(|e| e.to_string()).collect::<String>()
        );
        return Err(String::from("Failed to refresh library!"));
    }
    Ok(())
}

/// Tell backend to download cover/cover for game.
pub async fn download_cover(
    settings_handle: Arc<RwLock<Settings>>,
    game_handle: Arc<RwLock<MonarchGame>>,
) -> Result<(), String> {
    // Clone the game to hold across .awaits
    let game_clone: MonarchGame = match game_handle.read() {
        Ok(game) => game.clone(),
        Err(e) => {
            error!("monarch_games::commands::download_cover() Failed to acquire lock on game_handle! | Err: {e}");
            return Err(format!("Failed to download cover for game"));
        }
    };

    if let Err(e) = game_clone.download_cover(settings_handle).await {
        error!(
            "monarch_games::commands::download_cover() -> {}",
            e.chain().map(|e| e.to_string()).collect::<String>()
        );
        return Err(String::from("Failed to download cover"));
    }

    // Make sure image has been saved
    let path = PathBuf::from(&game_clone.cover_path);
    if !path_exists(&path) {
        warn!(
            "Cover reported finished downloading, not found: {}",
            game_clone.cover_path
        );

        for _ in 0..3 {
            std::thread::sleep(std::time::Duration::from_secs(1));
            if path_exists(&path) {
                break;
            }
        }

        error!(
            "monarch_games::commands::download_cover() Could not find: {}",
            game_clone.cover_path
        );
        return Err(format!(
            "Failed to download cover for: {} \nCover image not found!",
            game_clone.name
        ));
    }

    Ok(())
}

/// Tell backend to download cover/cover for game.
pub async fn download_artwork(
    settings_handle: Arc<RwLock<Settings>>,
    game_handle: Arc<RwLock<MonarchGame>>,
) -> Result<(), String> {
    // Clone the game to hold across .awaits
    let game_clone: MonarchGame = match game_handle.read() {
        Ok(game) => game.clone(),
        Err(e) => {
            error!("monarch_games::commands::download_artwork() Failed to acquire lock on game_handle! | Err: {e}");
            return Err(format!("Failed to download cover for game"));
        }
    };

    if let Err(e) = game_clone.download_artwork(settings_handle).await {
        error!(
            "monarch_games::commands::download_artwork() -> {}",
            e.chain().map(|e| e.to_string()).collect::<String>()
        );
        return Err(String::from("Failed to download artwork"));
    }

    Ok(())
}

/// Tell backend to generate a greyscale version of the game's cover.
/// Returns early if the greyscale image already exists on disk.
pub async fn download_greyscale(
    settings_handle: Arc<RwLock<Settings>>,
    game_handle: Arc<RwLock<MonarchGame>>,
) -> Result<(), String> {
    // Clone the game to hold across .awaits
    let game_clone: MonarchGame = match game_handle.read() {
        Ok(game) => game.clone(),
        Err(e) => {
            error!("monarch_games::commands::download_greyscale() Failed to acquire lock on game_handle! | Err: {e}");
            return Err(format!("Failed to download cover for game"));
        }
    };

    if let Err(e) = game_clone.download_greyscale(settings_handle).await {
        error!(
            "monarch_games::commands::download_greyscale() -> {}",
            e.chain().map(|e| e.to_string()).collect::<String>()
        );
        return Err(String::from("Failed to download greyscale cover"));
    }
    Ok(())
}

/// Launch a game
pub async fn launch_game(
    state_handle: Arc<RwLock<MonarchState>>,
    game_handle: Arc<RwLock<MonarchGame>>,
) -> Result<(), String> {
    // Clone the game to hold across .awaits
    let game_clone: MonarchGame = match game_handle.read() {
        Ok(game) => game.clone(),
        Err(e) => {
            error!("monarch_games::commands::download_cover() Failed to acquire lock on game_handle! | Err: {e}");
            return Err(format!("Failed to download cover for game"));
        }
    };

    info!("Launching game: {}", game_clone.name);

    if let Err(e) = game_clone.launch(state_handle).await {
        error!(
            "monarch_games::commands::launch_game() -> {}",
            e.chain().map(|e| e.to_string()).collect::<String>()
        );
        return Err(format!(
            "Something went wrong while launching: {}",
            game_clone.name
        ));
    }
    Ok(())
}

/// Tells Monarch to download specified game
pub async fn download_game(
    downloader_handle: Arc<RwLock<MonarchDownloader>>,
    game_handle: Arc<RwLock<MonarchGame>>,
    mut opts: DownloadOptions,
) -> Result<(), String> {
    // For best user experience Monarch downloads all games by itself
    // instead of having to rely on 3rd party launchers.
    info!("Installing: {}", opts.game_name);
    debug!("Using options: {:?}", opts);

    let state_handle: Arc<RwLock<MonarchState>>;
    match downloader_handle.read() {
        Ok(downloader) => state_handle = downloader.state_handle.clone(),
        Err(e) => {
            error!("monarch_games::commands::download_game() Failed to acquire read lock on downloader_handle! | Err: {e}");
            return Err(format!("Failed to start download for: {}", opts.game_name));
        }
    }

    if opts.folder.is_empty() {
        match state_handle.read() {
            Ok(state) => match state.get_settings_ptr().read() {
                Ok(settings) => {
                    opts.folder = settings.monarch.game_folder.clone();
                }
                Err(e) => {
                    error!("monarch_games::commands::download_game() Failed to lock on settings | Err: {e}");
                    return Err(String::from("Failed to read settings"));
                }
            },
            Err(e) => {
                error!("monarch_games::commands::download_game() Failed to lock on MONARCH_STATE | Err: {e}");
                return Err(String::from("Failed to read app state!"));
            }
        }
    }

    // Clone the game to hold across .awaits
    let mut game_clone: MonarchGame = match game_handle.read() {
        Ok(game) => game.clone(),
        Err(e) => {
            error!("monarch_games::commands::download_game() Failed to acquire lock on game_handle! | Err: {e}");
            return Err(format!("Failed to download cover for game"));
        }
    };

    if let Err(e) = game_clone
        .get_store()
        .install_game(downloader_handle, &mut game_clone, &opts)
        .await
    {
        error!(
            "monarch_games::commands::download_game() -> {}",
            e.chain().map(|e| e.to_string()).collect::<String>()
        );
        return Err(format!("Failed to install: {}", game_clone.name));
    }

    match game_handle.write() {
        Ok(mut game) => {
            *game = game_clone;
        }
        Err(e) => {
            error!("monarch_games::commands::download_game() Failed to acquire lock on game_handle for overwriting data! | Err: {e}");
            return Err(format!(
                "Failed to refresh library state after installing: {}!",
                game_clone.name
            ));
        }
    }

    Ok(())
}

/// Tells Monarch to download specified game
pub async fn update_game(
    settings_handle: Arc<RwLock<Settings>>,
    game_handle: Arc<RwLock<MonarchGame>>,
) -> Result<(), String> {
    // Clone the game to hold across .awaits
    let game_clone: MonarchGame = match game_handle.read() {
        Ok(game) => game.clone(),
        Err(e) => {
            error!("monarch_games::commands::update_game() Failed to acquire lock on game_handle! | Err: {e}");
            return Err(format!("Failed to download cover for game"));
        }
    };

    info!("Updating: {}", game_clone.name);

    if let Err(e) = game_clone
        .get_store()
        .update_game(settings_handle, &game_clone)
        .await
    {
        error!(
            "monarch_games::commands::update_game() -> {}",
            e.chain().map(|e| e.to_string()).collect::<String>()
        );
        return Err(format!("Failed to install: {}", game_clone.name));
    }

    match game_handle.write() {
        Ok(mut game) => {
            *game = game_clone;
        }
        Err(e) => {
            error!("monarch_games::commands::download_game() Failed to acquire lock on game_handle for overwriting data! | Err: {e}");
            return Err(format!(
                "Failed to refresh library state after installing: {}!",
                game_clone.name
            ));
        }
    }

    Ok(())
}

/// Returns the updates found by the latest update check for games managed by Monarch.
pub fn get_available_game_updates(
    state_handle: Arc<RwLock<MonarchState>>,
) -> VecDeque<MonarchGameUpdate> {
    match state_handle.read() {
        Ok(state) => state.get_available_updates().clone(),
        Err(e) => {
            error!(
                "monarch_games::commands::get_available_game_updates() Failed to lock on MONARCH_STATE | Err: {e}"
            );
            VecDeque::new()
        }
    }
}

/// Checks all installed games managed by Monarch for available updates.
///
/// This is the same check that runs automatically on start-up: results are
/// stored in app state and any detected updates are queued for download.
pub async fn check_for_game_updates(
    state_handle: Arc<RwLock<MonarchState>>,
    downloader_handle: Arc<RwLock<MonarchDownloader>>,
) -> Result<Vec<MonarchGameUpdate>, String> {
    // The Epic session handling in monarch_egs panics on some network
    // failures. Catch it here so a failed manual check can never take
    // Monarch down, mirroring the start-up update check.
    let check = futures::FutureExt::catch_unwind(std::panic::AssertUnwindSafe(
        super::updates::check_for_game_updates(state_handle, downloader_handle),
    ));

    match check.await {
        Ok(result) => result,
        Err(panic) => {
            error!(
                "monarch_games::commands::check_for_game_updates() Update check panicked! | Err: {panic:?}"
            );
            Err(String::from(
                "Something went wrong while checking for updates!",
            ))
        }
    }
}

/// Checks a single game managed by Monarch for updates and reports whether it
/// is up to date or an update was queued. Triggered from the
/// "Check for Updates" action in the actions modal.
pub async fn check_game_for_updates(
    state_handle: Arc<RwLock<MonarchState>>,
    downloader_handle: Arc<RwLock<MonarchDownloader>>,
    game_handle: Arc<RwLock<MonarchGame>>,
) -> Result<GameUpdateCheck, String> {
    // Clone the game to hold across .awaits
    let game_clone: MonarchGame = match game_handle.read() {
        Ok(game) => game.clone(),
        Err(e) => {
            error!("monarch_games::commands::check_game_for_updates() Failed to acquire lock on game_handle! | Err: {e}");
            return Err(format!("Failed to download cover for game"));
        }
    };

    // Same panic hardening as the library-wide check.
    let check = futures::FutureExt::catch_unwind(std::panic::AssertUnwindSafe(
        super::updates::check_game_for_updates(state_handle, downloader_handle, &game_clone),
    ));

    match check.await {
        Ok(result) => result,
        Err(panic) => {
            error!(
                "monarch_games::commands::check_game_for_updates() Update check panicked! | Err: {panic:?}"
            );
            Err(format!(
                "Something went wrong while checking {} for updates!",
                game_clone.name
            ))
        }
    }
}

/// Verifies the files of an installed game managed by Monarch and returns a
/// human-readable summary of the result. Triggered from the
/// "Verify Integrity of Files" action. `on_progress` is invoked with
/// (files checked, total files) whenever the whole-percent progress changes.
pub async fn verify_game_integrity(
    settings_handle: Arc<RwLock<Settings>>,
    game_handle: Arc<RwLock<MonarchGame>>,
    on_progress: Option<super::integrity::ProgressCallback>,
) -> Result<String, String> {
    // Clone the game to hold across .awaits
    let game_clone: MonarchGame = match game_handle.read() {
        Ok(game) => game.clone(),
        Err(e) => {
            error!("monarch_games::commands::verify_game_integrity() Failed to acquire lock on game_handle! | Err: {e}");
            return Err(format!("Failed to download cover for game"));
        }
    };

    info!("Verifying integrity of: {}", game_clone.name);

    // Manifest fetching in monarch_egs unwraps on some network failures;
    // catch panics so a failed verification can never take Monarch down.
    let verify = futures::FutureExt::catch_unwind(std::panic::AssertUnwindSafe(
        super::integrity::verify_game_integrity(settings_handle, &game_clone, on_progress),
    ));

    match verify.await {
        Ok(result) => result,
        Err(panic) => {
            error!(
                "monarch_games::commands::verify_game_integrity() Verification panicked! | Err: {panic:?}"
            );
            Err(String::from(
                "Something went wrong while verifying game files!",
            ))
        }
    }
}

/// Number of downloads either in progress or waiting in the queue.
pub fn get_pending_download_count(downloader_handle: Arc<RwLock<MonarchDownloader>>) -> usize {
    match downloader_handle.read() {
        Ok(downloader) => downloader.pending_job_count(),
        Err(e) => {
            error!(
                "monarch_games::commands::get_pending_download_count() Failed to lock on downloader | Err: {e}"
            );
            0
        }
    }
}

/// Tells Monarch to remove specified game
pub async fn remove_game(
    settings_handle: Arc<RwLock<Settings>>,
    game_handle: Arc<RwLock<MonarchGame>>,
) -> Result<(), String> {
    // Clone the game to hold across .awaits
    let game_clone: MonarchGame = match game_handle.read() {
        Ok(game) => game.clone(),
        Err(e) => {
            error!("monarch_games::commands::remove_game() Failed to acquire lock on game_handle! | Err: {e}");
            return Err(format!("Failed to download cover for game"));
        }
    };

    info!("Uninstalling: {}", game_clone.name);

    if let Err(e) = game_clone
        .get_store()
        .uninstall_game(settings_handle, &game_clone)
        .await
    {
        error!("monarch_games::commands::remove_game() -> {e}");
        return Err(format!("Failed to uninstall: {}", game_clone.name));
    }

    Ok(())
}

/// TODO: Come back and figure out the multiple store differentiation
pub async fn move_game_to_monarch(
    settings_handle: Arc<RwLock<Settings>>,
    game_handle: Arc<RwLock<MonarchGame>>,
) -> Result<(), String> {
    // Clone the game to hold across .awaits
    let game_clone: MonarchGame = match game_handle.read() {
        Ok(game) => game.clone(),
        Err(e) => {
            error!("monarch_games::commands::move_game_to_monarch() Failed to acquire lock on game_handle! | Err: {e}");
            return Err(format!("Failed to download cover for game"));
        }
    };

    info!(
        "Moving {} from {} to Monarch...",
        game_clone.name,
        game_clone.get_store_name()
    );

    // First remove the game from old store
    if let Err(e) = game_clone
        .get_store()
        .uninstall_game(settings_handle, &game_clone)
        .await
    {
        error!(
            "monarch_games::commands::move_game_to_monarch() -> {}",
            e.chain().map(|e| e.to_string()).collect::<String>()
        );
        return Err(format!(
            "Something went wrong while removing: {}",
            game_clone.name
        ));
    }

    /*
        // Then reinstall on Monarch
        if let Err(e) = monarch_client::download_game(&name, &store, &store_id).await {
            error!(
                "monarch_games::commands::move_game_to_monarch() -> {}",
                e.chain().map(|e| e.to_string()).collect::<String>()
            );
            return Err(format!("Something went wrong while downloading: {name}"));
        }
    */

    info!("Finished moving {} to Monarch", game_clone.name);
    Ok(())
}

/// Updates the properties of a game in the library.
pub async fn update_game_properties(
    state_handle: Arc<RwLock<MonarchState>>,
    game_handle: Arc<RwLock<MonarchGame>>,
) -> Result<(), String> {
    // Clone the game to hold across .awaits
    let game_clone: MonarchGame = match game_handle.read() {
        Ok(game) => game.clone(),
        Err(e) => {
            error!("monarch_games::commands::update_game_properties() Failed to acquire lock on game_handle! | Err: {e}");
            return Err(format!(
                "Something went wrong while updating game properties!"
            ));
        }
    };

    let db_pool: Arc<SqlitePool> = match state_handle.read() {
        Ok(state) => state.get_db_pool_arc(),
        Err(e) => {
            error!("monarch_games::commands::update_game_properties() Failed to acquire lock on state_handle! | Err: {e}");
            return Err(format!(
                "Something went wrong while updating game properties!"
            ));
        }
    };

    info!("Updating properties for: {}", game_clone.name);

    match library::update_game_properties_in_db(db_pool, &game_clone).await {
        Ok(_) => Ok(()),
        Err(e) => {
            error!(
                "monarch_games::commands::update_game_properties() -> {}",
                e.chain().map(|e| e.to_string()).collect::<String>()
            );
            Err(String::from(
                "Something went wrong while updating game properties!",
            ))
        }
    }
}

pub fn proton_versions() -> Result<Vec<ProtonVersion>, String> {
    #[cfg(not(target_os = "linux"))]
    return Ok(vec![]);

    #[cfg(target_os = "linux")]
    {
        // Get libraryfolders.vdf
        let library_path = match steam::get_default_libraryfolders_location() {
            Ok(p) => p,
            Err(e) => {
                error!(
                    "monarch_games::commands::proton_versions() -> {}",
                    e.chain().map(|e| e.to_string()).collect::<String>()
                );
                return Err(String::from(
                    "Something went wrong while getting proton versions!",
                ));
            }
        };

        // Then get proton versions
        match get_proton_versions(&library_path) {
            Ok(p) => Ok(p),
            Err(e) => {
                error!(
                    "monarch_games::commands::proton_versions() -> {}",
                    e.chain().map(|e| e.to_string()).collect::<String>()
                );
                Err(String::from(
                    "Something went wrong while getting proton versions!",
                ))
            }
        }
    }
}

/// Checks which platforms are supported for a game from Epic Games Store.
/// Returns SupportedPlatforms indicating Windows/Linux/Mac support.
pub async fn check_egs_platform_support(
    settings_handle: Arc<RwLock<Settings>>,
    game_handle: Arc<RwLock<MonarchGame>>,
) -> Result<SupportedPlatforms, String> {
    // Clone the game to hold across .awaits
    let game_clone: MonarchGame = match game_handle.read() {
        Ok(game) => game.clone(),
        Err(e) => {
            error!("monarch_games::commands::update_game_properties() Failed to acquire lock on game_handle! | Err: {e}");
            return Err(format!("Failed to download cover for game"));
        }
    };

    let namespace = game_clone
        .stores
        .iter()
        .find(|s| s.name == "epicgames")
        .map(|s| s.store_id.clone())
        .unwrap_or_default();

    if namespace.is_empty() {
        error!(
            "monarch_games::commands::check_egs_platform_support() Missing Epic Games namespace for {}",
            game_clone.name
        );
        return Err("Missing Epic Games namespace".to_string());
    }

    let mut client = EgsClient::new();
    if let Err(e) = client.load_existing_user(settings_handle).await {
        error!(
            "monarch_games::commands::check_egs_platform_support() Failed to load EGS user | Err: {}",
            e
        );
        return Err("Failed to load Epic Games user".to_string());
    }

    match client.check_platform_support(&namespace).await {
        Ok(support) => Ok(support),
        Err(e) => {
            error!(
                "monarch_games::commands::check_egs_platform_support() -> {}",
                e.chain().map(|e| e.to_string()).collect::<String>()
            );
            Err("Failed to check platform support".to_string())
        }
    }
}

pub async fn manual_add_game(
    state_handle: Arc<RwLock<MonarchState>>,
    mut game: MonarchGame,
) -> Result<(), String> {
    info!("User adding game binary: {:?}", game);

    let settings_handle: Arc<RwLock<Settings>>;

    match state_handle.read() {
        Ok(state) => {
            settings_handle = state.get_settings_ptr();
        }
        Err(e) => {
            error!("monarch_games::commands::manual_add_game() Failed to acquire lock on state_handle! | Err: {e}");
            return Err(format!("Failed to manually register: {}", game.name));
        }
    };

    game.manually_generate_id(state_handle.clone());

    if monarch_fs::is_in_cache_dir(settings_handle.clone(), &PathBuf::from(&(game.cover_path))) {
        info!("Found cover in cache, copying to library");

        match monarch_fs::copy_cache_to_library(settings_handle, &PathBuf::from(&(game.cover_path)))
        {
            Ok(path) => {
                info!("Copied cover to library: {}", path.display());
                game.cover_path = path.to_str().unwrap().to_string();
            }
            Err(e) => {
                error!(
                    "monarch_games::commands::manual_add_game() -> {}",
                    e.chain().map(|e| e.to_string()).collect::<String>()
                );
            }
        }
    }

    if let Err(e) = monarch_library::library::add_game(state_handle, &game).await {
        error!(
            "monarch_games::commands::manual_add_game() -> {}",
            e.chain().map(|e| e.to_string()).collect::<String>()
        );
        return Err(format!("Failed to add game: {}", game.name));
    }

    return Ok(());
}

pub async fn get_executables(
    state_handle: Arc<RwLock<MonarchState>>,
    game_handle: Arc<RwLock<MonarchGame>>,
) -> Result<Vec<PathBuf>, String> {
    // Clone the game to hold across .awaits
    let mut game_clone: MonarchGame = match game_handle.read() {
        Ok(game) => game.clone(),
        Err(e) => {
            error!("monarch_games::commands::get_executables() Failed to acquire lock on game_handle! | Err: {e}");
            return Err(format!("Failed to get list of executables!"));
        }
    };

    if game_clone.properties.install_dir.is_empty() {
        #[cfg(target_os = "linux")]
        use super::linux::steam;

        #[cfg(target_os = "windows")]
        use super::windows::steam;

        #[cfg(target_os = "macos")]
        use super::macos::steam;

        // Get the installation folder of game from libraryfolders.vdf
        match steam::get_default_libraryfolders_location() {
            Ok(path) => {
                use crate::monarch_utils::monarch_vdf;

                match monarch_vdf::get_install_dir(&game_clone, &path) {
                    Ok(path) => {
                        game_clone.properties.install_dir = path.to_string_lossy().to_string();
                    }
                    Err(e) => {
                        error!(
                            "monarch_games::commands::get_executables() -> {}",
                            e.chain().map(|e| e.to_string()).collect::<String>()
                        );
                        return Err(format!(
                            "Set the correct installation directory for: {}",
                            game_clone.name
                        ));
                    }
                }
            }
            Err(e) => {
                error!(
                    "monarch_games::commands::get_executables() -> {}",
                    e.chain().map(|e| e.to_string()).collect::<String>()
                );
                return Err(format!(
                    "Failed to get executables for game: {}",
                    game_clone.name
                ));
            }
        }
    }

    let executables: Vec<PathBuf>;
    // Search for executable files in the installation directory
    match monarch_fs::get_executables(&PathBuf::from(&game_clone.properties.install_dir)) {
        Ok(exes) => {
            executables = exes;
        }
        Err(e) => {
            error!(
                "monarch_games::commands::get_executables() -> {}",
                e.chain().map(|e| e.to_string()).collect::<String>()
            );
            return Err(format!(
                "Failed to get executables for game: {}",
                game_clone.name
            ));
        }
    }

    // Update the game properties
    //
    // NOTE: The `RwLockReadGuard` must be dropped *before* the `.await` below.
    // Holding it across the await makes the resulting future `!Send`, which
    // breaks spawning (tokio, iced's Task::perform, etc.).
    let db_pool = state_handle
        .read()
        .ok()
        .map(|state| state.get_db_pool_arc());
    if let Some(db_pool) = db_pool {
        if let Err(e) = library::update_game_properties_in_db(db_pool, &game_clone).await {
            error!(
                "monarch_games::commands::get_executables() -> {}",
                e.chain().map(|e| e.to_string()).collect::<String>()
            );
        }
    }
    match game_handle.write() {
        Ok(mut game) => {
            *game = game_clone;
        }
        Err(e) => {
            error!("monarch_games::commands::get_executables() Failed to acquire write lock on game_handle! | Err: {e}");
        }
    }

    Ok(executables)
}

pub async fn get_game_properties(
    state_handle: Arc<RwLock<MonarchState>>,
    game_handle: Arc<RwLock<MonarchGame>>,
) {
    // Clone the game to hold across .awaits
    let mut game_clone: MonarchGame = match game_handle.read() {
        Ok(game) => game.clone(),
        Err(e) => {
            error!("monarch_games::commands::get_executables() Failed to acquire lock on game_handle! | Err: {e}");
            return;
        }
    };

    if let Err(e) = monarch_client::get_game_properties(state_handle, &mut game_clone).await {
        error!(
            "monarch_games::commands::get_executables() -> {}",
            e.chain().map(|e| e.to_string()).collect::<String>()
        );
    }

    match game_handle.write() {
        Ok(mut game) => {
            *game = game_clone;
        }
        Err(e) => {
            error!("monarch_games::commands::get_executables() Failed to acquire lock on game_handle! | Err: {e}");
            return;
        }
    };
}

pub async fn manual_remove_game(
    state_handle: Arc<RwLock<MonarchState>>,
    game_handle: Arc<RwLock<MonarchGame>>,
) -> Result<(), String> {
    // Clone the game to hold across .awaits
    let game_clone: MonarchGame = match game_handle.read() {
        Ok(game) => game.clone(),
        Err(e) => {
            error!("monarch_games::commands::get_executables() Failed to acquire lock on game_handle! | Err: {e}");
            return Err(String::from("Failed to remove manually added game!"));
        }
    };

    info!("User removing game: {:?}", game_clone);
    if let Err(e) = library::remove_game(state_handle, &game_clone).await {
        error!(
            "monarch_games::commands::manual_remove_game() -> {}",
            e.chain().map(|e| e.to_string()).collect::<String>()
        );
        return Err(format!("Failed to remove: {}", game_clone.name));
    }
    Ok(())
}

pub fn umu_is_installed() -> bool {
    #[cfg(target_os = "linux")]
    {
        use super::linux::umu;
        return umu::umu_is_installed();
    }

    #[cfg(not(target_os = "linux"))]
    false
}

pub fn install_umu(settings_handle: Arc<RwLock<Settings>>) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        use super::linux::umu;
        info!("Downloading umu-launcher...");

        if let Err(e) = umu::install_umu(settings_handle) {
            error!(
                "monarch_games::commands::install_umu() -> {}",
                e.chain().map(|e| e.to_string()).collect::<String>()
            );
            return Err(format!("Failed to download umu-launcher!"));
        }

        return Ok(());
    }

    #[cfg(not(target_os = "linux"))]
    {
        use tracing::warn;
        warn!("Attempted to download umu-launcher under something other than Linux!");
        return Err(format!("Can only use umu-launcher under Linux!"));
    }
}

pub fn steamcmd_is_installed(settings_handle: Arc<RwLock<Settings>>) -> bool {
    use super::steam_client;
    steam_client::steamcmd_is_installed(settings_handle)
}

pub async fn install_steamcmd(settings_handle: Arc<RwLock<Settings>>) -> Result<(), String> {
    use super::steam_client;
    if let Err(e) = steam_client::install_steamcmd(settings_handle).await {
        error!(
            "monarch_games::commands::install_steamcmd() -> {}",
            e.chain().map(|e| e.to_string()).collect::<String>()
        );
        return Err(String::from("Failed to download SteamCMD!"));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn remove_umu() -> Result<(), String> {
    if let Err(e) = umu::remove_umu() {
        error!(
            "monarch_games::commands::remove_umu() -> {}",
            e.chain().map(|e| e.to_string()).collect::<String>()
        );
        return Err(String::from("Failed to remove Umu launcher!"));
    }
    Ok(())
}

pub fn remove_steamcmd(settings_handle: Arc<RwLock<Settings>>) -> Result<(), String> {
    if let Err(e) = steam_client::remove_steamcmd(settings_handle) {
        error!(
            "monarch_games::commands::remove_steamcmd() -> {}",
            e.chain().map(|e| e.to_string()).collect::<String>()
        );
        return Err(String::from("Failed to remove SteamCMD!"));
    }
    Ok(())
}

/// Generate a String representation to the user of what Monarch does
/// when launching a game.
pub async fn view_launch_command(
    game_handle: Arc<RwLock<MonarchGame>>,
    _state_handle: Arc<RwLock<MonarchState>>,
    executable_path: &str,
) -> Result<String, String> {
    let game = match game_handle.read() {
        Ok(g) => g.clone(),
        Err(e) => {
            error!("monarch_games::commands::view_launch_command() Failed to acquire read lock on game_handle! | Err: {e}");
            return Err(String::from("Failed to read game properties!"));
        }
    };

    let exe_str = if !executable_path.trim().is_empty() {
        executable_path.trim().to_string()
    } else if let Some(ref saved_exe) = game.executable_path {
        saved_exe.trim().to_string()
    } else {
        String::new()
    };

    if exe_str.is_empty() {
        if let Some(args) = game.launch_args.as_deref() {
            let trimmed = args.trim();
            if !trimmed.is_empty() {
                return Ok(trimmed.to_string());
            }
        }
        error!("monarch_games::commands::view_launch_command() executable_path is None!");
        return Ok(String::from(""));
    }

    #[cfg(target_os = "linux")]
    let exe_name: String = PathBuf::from(&exe_str)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or(exe_str);

    // Dirty solution for displaying launch arg on windows
    // TODO: Fix it properly later
    #[cfg(target_os = "windows")]
    {
        let mut display: Vec<String> = Vec::new();

        for args in [game.env_args.as_deref(), game.launch_args.as_deref()]
            .into_iter()
            .flatten()
        {
            let args = args.trim();
            if !args.is_empty() {
                display.push(args.to_string());
            }
        }

        Ok(display.join(" "))
    }

    #[cfg(target_os = "linux")]
    {
        Ok(umu::build_launch_command_string(
            &exe_name,
            game.compatibility.as_deref(),
            game.compatibility_opts.as_ref(),
            game.launch_args.as_deref(),
            game.env_args.as_deref(),
        ))
    }
}

/// Regenerate a launch command string in-place when compatibility options,
/// compatibility layer, or executable selection change, while preserving
/// unknown user arguments.
pub fn regenerate_launch_command(
    executable_path: Option<&str>,
    compatibility: Option<&str>,
    compat_opts: &crate::monarch_games::games::CompatOptions,
    existing_command: &str,
) -> String {
    let exe_name = executable_path
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| {
            PathBuf::from(s)
                .file_name()
                .map(|f| f.to_string_lossy().to_string())
        })
        .unwrap_or_default();

    #[cfg(target_os = "linux")]
    {
        umu::build_launch_command_string(
            &exe_name,
            compatibility,
            Some(compat_opts),
            Some(existing_command),
            None,
        )
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = (exe_name, compatibility, compat_opts);
        existing_command.to_string()
    }
}

/// Sync known flags in an edited launch command string back into `CompatOptions`.
pub fn sync_compat_opts_from_launch_command(
    launch_command: &str,
    compat_opts: &mut crate::monarch_games::games::CompatOptions,
) {
    #[cfg(target_os = "linux")]
    {
        umu::sync_compat_options_from_command(launch_command, compat_opts);
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (launch_command, compat_opts);
    }
}
