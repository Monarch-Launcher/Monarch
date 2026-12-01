use super::stores::StoreType;
use anyhow::{bail, Context, Result};
use async_trait::async_trait;
use scraper::{Html, Selector};
use serde::Deserialize;
use serde_json::Value;
use simple_steam_totp::generate;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::RwLock;
use tokio::task;
use tracing::{debug, error, info, warn};

use super::monarchgame::MonarchGame;
use crate::monarch_games::games::GameType;
use crate::monarch_games::monarchgame::GameImageType;
use crate::monarch_games::monarchgame::StoreInfo;
use crate::monarch_games::stores::DownloadOptions;
use crate::monarch_games::stores::StoreEnum;
use crate::monarch_games::stores::SearchFilter;
use crate::monarch_library::library;
use crate::monarch_utils;
use crate::monarch_utils::api::SearchParams;
use crate::monarch_utils::monarch_credentials::get_password;
use crate::monarch_utils::monarch_fs::{generate_cache_image_path, generate_library_image_path};
use crate::monarch_utils::monarch_game_downloader::MonarchDownloader;
use crate::monarch_utils::monarch_http;
use crate::monarch_utils::monarch_settings::LauncherSettings;
use crate::monarch_utils::monarch_settings::Settings;
use crate::monarch_utils::monarch_state::MonarchState;

#[cfg(target_os = "windows")]
use super::windows::steam;

#[cfg(target_os = "macos")]
use super::macos::steam;

#[cfg(target_os = "linux")]
use super::linux::steam;
#[cfg(target_os = "linux")]
use super::linux::umu;

/*
* This file acts like a general interface between commands.rs and Steam.
*
* Basically just some fancy OS specific behaviour gets abstracted away for easier readabilty.
*/

pub struct SteamClient {}

impl SteamClient {
    pub fn new() -> Self {
        Self {}
    }
}

#[async_trait]
impl StoreType for SteamClient {
    async fn search_games(
        &self,
        state_handle: Arc<RwLock<MonarchState>>,
        name: &str,
        _filter: &SearchFilter,
    ) -> Result<Vec<MonarchGame>> {
        find_game(state_handle, name).await
    }

    async fn install_game(
        &mut self,
        downloader_handle: Arc<RwLock<MonarchDownloader>>,
        game: &mut MonarchGame,
        _opts: &DownloadOptions,
    ) -> Result<()> {
        let state_handle: Arc<RwLock<MonarchState>>;

        match downloader_handle.read() {
            Ok(downloader) => state_handle = downloader.state_handle.clone(),
            Err(e) => {
                bail!("steam_client::install_game() Failed to acquire read lock on state_handle! | Err: {e}");
            }
        };

        let game: MonarchGame = download_game(state_handle.clone(), &game.name, &game.get_store_id())
            .await
            .with_context(|| "steam_client::install_game() -> ")?;

        // First write to permanent store
        library::add_game(state_handle.clone(), &game)
            .await
            .with_context(|| "steam_client::install_game() -> ")?;

        // Then add to the application state list of games
        match state_handle.write() {
            Ok(mut state) => state.push_game(game),
            Err(e) => {
                bail!("steam_client::install_game() Failed to acquire write lock on state_handle! | Err: {e}");
            }
        }

        Ok(())
    }

    async fn uninstall_game(
        &self,
        settings_handle: Arc<RwLock<Settings>>,
        game: &MonarchGame,
    ) -> Result<()> {
        match game.get_store_name().as_str() {
            "steam" => uninstall_client_game(&game.get_store_id())
                .with_context(|| "steam_client::uninstall_game() -> "),
            "steamcmd" => uninstall_game(settings_handle, &game.get_store_id())
                .await
                .with_context(|| "steam_client::uninstall_game() -> "),
            _ => {
                bail!(
                    "Invalid store! Expected 'steam' or 'steamcmd', instead got: {}!",
                    game.get_store_name()
                )
            }
        }
    }

    async fn update_game(
        &mut self,
        settings_handle: Arc<RwLock<Settings>>,
        game: &MonarchGame,
    ) -> Result<()> {
        update_game(settings_handle, &game.get_store_id())
            .await
            .with_context(|| "steam_client::update_game() -> ")
    }

    fn game_is_installed(&self, _store_id: &str) -> bool {
        unimplemented!()
    }

    fn store_enabled(&self, settings_handle: Arc<RwLock<Settings>>) -> bool {
        let settings = match settings_handle.read() {
            Ok(settings) => settings,
            Err(e) => {
                error!(
                    "steam_client::store_enabled() Failed to acquire read lock on settings_handle! | Err: {}",
                    e
                );
                return false;
            }
        };
        settings.steam.manage
    }

    async fn launch_game(
        &mut self,
        state_handle: Arc<RwLock<MonarchState>>,
        game: &MonarchGame,
    ) -> Result<()> {
        #[cfg(target_os = "linux")]
        {
            if game.executable_path.is_some() {
                umu::umu_run(game, state_handle).await
            } else {
                launch_client_game(game)
            }
        }

        #[cfg(not(target_os = "linux"))]
        {
            match game.get_store_name().as_str() {
                "steam" => launch_client_game(game),
                "steamcmd" => {
                    let game_clone: MonarchGame = game.clone();
                    let settings_handle_clone = match state_handle.read() {
                        Ok(state) => {
                            state.get_settings_ptr()
                        }
                        Err(e) => {
                            bail!("steam_client::SteamClient::launch_game() Failed to acquire read lock on state_handle! | Err: {e}")
                        }
                    };
                    task::spawn(async move {
                        if let Err(e) = launch_cmd_game(settings_handle_clone, &game_clone).await {
                            error!(
                                "steam_client::SteamClient::launch_game() -> {}",
                                e.chain().map(|e| e.to_string()).collect::<String>()
                            );
                        }
                    });
                    Ok(())
                }
                _ => bail!("Neither Steam client nor SteamCMD was detected as game store!"),
            }
        }
    }
}

/// Returns if SteamCMD is installed on system or not.
pub fn steamcmd_is_installed(settings_handle: Arc<RwLock<Settings>>) -> bool {
    steam::steamcmd_is_installed(settings_handle)
}

/// Downloads and installs SteamCMD on users computer.
pub async fn install_steamcmd(settings_handle: Arc<RwLock<Settings>>) -> Result<()> {
    steam::install_steamcmd(settings_handle.clone())
        .await
        .with_context(|| "steam_client::install_steamcmd() -> ")?;

    // Perform initial run of SteamCMD to create necessary files
    steam::steamcmd_command(settings_handle.clone(), vec!["+quit"])
        .await
        .with_context(|| "steam_client::install_steamcmd() -> ")?;

    // Symlink files needed for SteamCMD globaluser
    #[cfg(target_os = "linux")]
    {
        use crate::{monarch_games::linux::steam, monarch_utils::monarch_fs::get_monarch_home};

        let src_path: PathBuf = steam::get_default_location()
            .with_context(|| "steam_client::install_steamcmd() -> ")?;

        /*
        -------- Use this when figuring out how to put steamcmd in .local/bin and .local/lib --------

        let dest_path: PathBuf = get_unix_home()
            .unwrap()
            .join(".local")
            .join("lib")
            .join("steamcmd")
            .join("linux32");
        */

        let dest_path: PathBuf = get_monarch_home(settings_handle.clone())
            .join("steamcmd")
            .join("linux32");

        let reaper_src: PathBuf = src_path.join("ubuntu12_32").join("reaper");
        let wrapper_src: PathBuf = src_path.join("ubuntu12_32").join("steam-launch-wrapper");
        let steamservice_src: PathBuf = src_path.join("ubuntu12_32").join("steamservice.so");

        let reaper_dest: PathBuf = dest_path.join("reaper");
        let wrapper_dest: PathBuf = dest_path.join("steam-launch-wrapper");
        let steamservice_dest: PathBuf = dest_path.join("steamservice.so");

        std::os::unix::fs::symlink(&reaper_src, &reaper_dest).with_context(|| {
            format!(
                "steam_client::install_steamcmd() Failed to symlink: {} -> {} | Err: ",
                reaper_src.display(),
                reaper_dest.display()
            )
        })?;
        std::os::unix::fs::symlink(&wrapper_src, &wrapper_dest).with_context(|| {
            format!(
                "steam_client::install_steamcmd() Failed to symlink: {} -> {} | Err: ",
                wrapper_src.display(),
                wrapper_dest.display()
            )
        })?;
        std::os::unix::fs::symlink(&steamservice_src, &steamservice_dest).with_context(|| {
            format!(
                "steam_client::install_steamcmd() Failed to symlink: {} -> {} | Err: ",
                steamservice_src.display(),
                steamservice_dest.display()
            )
        })?;
    }

    // Initial login to cache user credentials
    // Scope the read lock so the guard is dropped before any `.await`
    // (std::sync::RwLockReadGuard is !Send and must not be held across await points,
    // otherwise the future is not Send and iced::Task::perform rejects it).
    let login_arg: String = {
        let settings = match settings_handle.read() {
            Ok(settings) => settings,
            Err(e) => bail!(
                "steam_client::install_steamcmd() Failed to get settings read lock | Err: {}",
                e
            ),
        };

        get_steamcmd_login(&settings.steam)
            .with_context(|| "steam_client::install_steamcmd() -> ")?
    };

    steam::steamcmd_command(
        settings_handle.clone(),
        vec!["-globaluser", &login_arg, "+quit"],
    )
    .await
    .with_context(|| "steam_client::install_steamcmd() -> ")?;

    Ok(())
}

pub fn remove_steamcmd(settings_handle: Arc<RwLock<Settings>>) -> Result<()> {
    if !steamcmd_is_installed(settings_handle) {
        warn!("SteamCMD not found!");
        bail!("SteamCMD not found!")
    }

    // TODO: Remove SteamCMD
    Ok(())
}

/// Returns games installed by Steam Client.
pub async fn get_library(state_handle: Arc<RwLock<MonarchState>>) -> Vec<MonarchGame> {
    let mut games = steam::get_library(state_handle).await;
    for game in &mut games {
        game.is_installed = true;
    }
    games
}

/// Attempts to launch Steam Client game.
pub fn launch_client_game(game: &MonarchGame) -> Result<()> {
    let id = game.get_store_id();
    let args = game
        .launch_args
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "No executable (launches via external launcher)");

    let command: String = if let Some(args) = args {
        format!("steam://run/{id}//{args}/")
    } else {
        format!("steam://rungameid/{id}")
    };
    steam::run_command(&command).with_context(|| "steam_client::launch_game() -> ")
}

/// Attempts to uninstall a Steam Client game.
pub fn uninstall_client_game(id: &str) -> Result<()> {
    let mut command: String = String::from("steam://uninstall/");
    command.push_str(id);
    steam::run_command(&command).with_context(|| "steam_client::launch_game() -> ")
}

/// Attemps to launch SteamCMD game.
pub async fn launch_cmd_game(
    settings_handle: Arc<RwLock<Settings>>,
    game: &MonarchGame,
) -> Result<()> {
    // The read guard must live inside its own scope so it is dropped before
    // the `.await` below: `std::sync::RwLockReadGuard` is not `Send`, so
    // holding it across an await makes futures built on this one
    // non-sendable when spawned onto background tasks.
    let login_arg: String = {
        let settings = match settings_handle.read() {
            Ok(settings) => settings,
            Err(e) => bail!(
                "steam_client::launch_cmd_game() Failed to get settings read lock | Err: {}",
                e
            ),
        };

        get_steamcmd_login(&settings.steam)
            .with_context(|| "steam_client::launch_cmd_game() -> ")?
    };

    let id = game.get_store_id();

    let args: Vec<&str> = vec![
        "+@ShutdownOnFailedCommand 1",
        &login_arg,
        "+app_launch",
        &id,
        game.launch_args.as_deref().unwrap_or_default(),
    ];

    steam::steamcmd_command(settings_handle, args)
        .await
        .with_context(|| "steam_client::launch_cmd_game() -> ")
}

/// Download a Steam game via Monarch and SteamCMD.
pub async fn download_game(
    state_handle: Arc<RwLock<MonarchState>>,
    name: &str,
    id: &str,
) -> Result<MonarchGame> {

    let settings_handle = match state_handle.read() {
        Ok(state) => state.get_settings_ptr(),
        Err(e) => {
            bail!("monarch_client::search_games() Failed to acquire read lock on state_handle! | Err: {e}")
        }
    };
    
    let login_arg = {
        let settings = match settings_handle.read() {
            Ok(settings) => settings,
            Err(e) => bail!(
                "steam_client::download_game() Failed to get settings read lock | Err: {}",
                e
            ),
        };

        if !settings.steam.manage {
            warn!("steam_client::download_game() User tried to install game without allowing Monarch to manage Steam! Cancelling download...");
            bail!(
                "steam_client::download_game() | Err: Not allowed to manage games. Check settings."
            )
        }

        let mut install_dir: PathBuf = PathBuf::from(&settings.monarch.game_folder);
        let sanitized_name: String = name.replace(" ", "\\ ");
        install_dir.push(sanitized_name);

        // Directory argument
        // TODO: Figure out why force_install_dir wipes libraryfolders.vdf
        //let mut install_dir_arg: String = String::from("+force_install_dir ");
        //install_dir_arg.push_str(&install_dir.to_string_lossy());

        // Login argument
        get_steamcmd_login(&settings.steam).with_context(|| "steam_client::download_game() -> ")?
    };

    // App ID argument
    let mut download_arg = String::from("+app_update ");
    download_arg.push_str(id);
    download_arg.push_str(" validate");

    // Build the command as a string with arguments in order
    let command: Vec<&str> = vec![
        "+@ShutdownOnFailedCommand 1",
        &login_arg,
        &download_arg,
        "+quit",
    ];

    // TODO: Wait for Steamcmd to return
    // TODO: steam::steamcmd_command() should wait for SteamCMD to finish
    steam::steamcmd_command(settings_handle.clone(), command)
        .await
        .with_context(|| "steam_client::download_game() -> ")?;

    let mut monarchgame: MonarchGame =
        parse_steam_ids(state_handle, &[String::from(id)], false, true).await[0].clone();

    monarchgame.stores.push(StoreInfo {
        name: StoreEnum::Other("steamcmd".to_string()),
        store_id: id.to_string(),
        store_url: "".to_string(),
    });

    monarchgame.managed_by_monarch = true;

    Ok(monarchgame)
}

/// Uninstall a Steam game via SteamCMD
pub async fn uninstall_game(settings_handle: Arc<RwLock<Settings>>, id: &str) -> Result<()> {
    // The read guard must live inside its own scope so it is dropped before
    // the `.await` below: `std::sync::RwLockReadGuard` is not `Send`, so
    // holding it across an await makes futures built on this one
    // non-sendable when spawned onto background tasks.
    let login_arg: String = {
        let settings = match settings_handle.read() {
            Ok(settings) => settings,
            Err(e) => bail!(
                "steam_client::uninstall_game() Failed to get settings read lock | Err: {}",
                e
            ),
        };

        if !settings.steam.manage {
            warn!("steam_client::uninstall_game() User tried to uninstall game without allowing Monarch to manage Steam! Cancelling uninstall...");
            bail!("steam_client::uninstall_game() | Err: Not allowed to manage games. Check settings.")
        }

        get_steamcmd_login(&settings.steam)?
    };

    let remove_arg: String = format!("+app_uninstall {id}");
    let command: Vec<&str> = vec![
        "+@ShutdownOnFailedCommand 1",
        &login_arg,
        &remove_arg,
        "+quit",
    ];

    steam::steamcmd_command(settings_handle, command)
        .await
        .with_context(|| "steam_client::uninstall_game() -> ")
}

/// Uninstall a Steam game via SteamCMD
pub async fn update_game(settings_handle: Arc<RwLock<Settings>>, id: &str) -> Result<()> {
    // The read guard must live inside its own scope so it is dropped before
    // the `.await` below: `std::sync::RwLockReadGuard` is not `Send`, so
    // holding it across an await makes futures built on this one
    // non-sendable when spawned onto background tasks.
    let login_arg: String = {
        let settings = match settings_handle.read() {
            Ok(settings) => settings,
            Err(e) => bail!(
                "steam_client::update_game() Failed to get settings read lock | Err: {}",
                e
            ),
        };

        if !settings.steam.manage {
            warn!("steam_client::update_game() User tried to update game without allowing Monarch to manage Steam! Cancelling update...");
            bail!("steam_client::update_game() | Err: Not allowed to manage games. Check settings.")
        }

        get_steamcmd_login(&settings.steam)?
    };

    let update_arg: String = format!("+app_update {id} validate");
    let command: Vec<&str> = vec![
        "+@ShutdownOnFailedCommand 1",
        &login_arg,
        &update_arg,
        "+quit",
    ];

    steam::steamcmd_command(settings_handle, command)
        .await
        .with_context(|| "steam_client::update_game() -> ")
}

pub fn get_steamcmd_exe(settings_handle: Arc<RwLock<Settings>>) -> PathBuf {
    steam::get_steamcmd_exe(settings_handle)
}

/// Converts SteamApp ids into MonarchGames.
pub async fn parse_steam_ids(
    state_handle: Arc<RwLock<MonarchState>>,
    ids: &[String],
    is_cache: bool,
    using_monarch: bool,
) -> Vec<MonarchGame> {
    let mut tasks = Vec::new();
    let mut games: Vec<MonarchGame> = Vec::new();

    for id in ids {
        let new_task = if using_monarch {
            let settings_handle = match state_handle.read() {
                Ok(state) => state.get_settings_ptr(),
                Err(e) => {
                    error!("steam_client::parse_steam_ids() Failed to acquire read lock on state_handle! | Err: {e}");
                    return vec![]
                }
            };

            task::spawn(parse_id_monarch_com(
                settings_handle.clone(),
                id.clone(),
                is_cache,
            ))
        } else {
            task::spawn(parse_id_steampowered_com(
                state_handle.clone(),
                id.clone(),
                is_cache,
            ))
        };
        tasks.push(new_task);
    }

    for task in tasks {
        if let Ok(finished_task) = task.await {
            match finished_task {
                Ok(game) => {
                    games.push(game);
                }
                Err(e) => {
                    error!("steam_client::parse_steam_ids() Failed to parse game! | Err: {}", e.chain().map(|e| e.to_string()).collect::<String>());
                }
            }
        }
    }

    games
}

/// Since login is used for multiple commands it gets
/// abstracted to it's own function.
fn get_steamcmd_login(steam_settings: &LauncherSettings) -> Result<String> {
    let username: &str = &steam_settings.username;
    let password: String = match get_password("steam", &username) {
        Ok(p) => p,
        Err(e) => {
            warn!("steam_client::get_steamcmd_login() Failed to get password for {username}! | Err: {e}");
            info!("SteamCMD will prompt for password.");
            String::from("")
        }
    };

    // Login argument
    let mut login_arg = format!("+login {username}");

    if !password.is_empty() {
        login_arg.push_str(&format!(" {password}"));
    }

    // Current solution is to store the secret in keystore, which essentially
    // disables the point of 2fa, at least on computers with Monarch.
    // TODO: Look into other possible solutions for Steamgaurd.
    match get_password("steam-secret", username) {
        Ok(secret) => {
            debug!("Found secret: {secret}");
            if !secret.is_empty() {
                info!("Steam TOTP detected in Monarch!");
                let totp = generate(&secret).unwrap();
                login_arg.push_str(&format!(" {totp}"));
            } else {
                warn!("Steam TOTP was found! However the string was empty.");
            }
        }
        Err(e) => {
            error!("steam_client::get_steamcmd_login() Did not find steam secret. | Err: {e}");
            warn!("No Steam TOTP detected! Might require mobile 2fa.");
        }
    }

    Ok(login_arg)
}

/// Helper function to parse individual steam ids. Allows for concurrent parsing.
async fn parse_id_monarch_com(
    settings_handle: Arc<RwLock<Settings>>,
    id: String,
    is_cache: bool,
) -> Result<MonarchGame> {
    let monarch_url: &str = std::env!("MONARCH_URL");
    info!("Parsing {id} via {monarch_url}.");

    let games = monarch_utils::api::search_games(SearchParams{name: None, id: None, store: Some(StoreEnum::Steam.to_string()), store_id: Some(id.clone()), limit: 1})
        .await
        .with_context(|| "steam_client::parse_id_monarch_com() -> ")?;

    let mut game: MonarchGame = match games.first() {
        Some(game) => game.clone(),
        None => {
            bail!("{monarch_url} returned no matches for Steam game with app_id: {id}")
        }
    };

    let stores = monarch_utils::api::get_stores(&game.id)
        .await
        .with_context(|| "")?
        .into_iter()
        .filter(|s| s.name == StoreEnum::Steam)
        .collect::<Vec<StoreInfo>>();

    if !stores.is_empty() {
        game.stores.push(stores[0].clone());
    }

    if is_cache {
        let path: String = String::from(
            generate_cache_image_path(
                settings_handle.clone(),
                &game.name,
                GameImageType::Cover,
            )
            .to_str()
            .unwrap(),
        );
        game.cover_path = path;
    } else {
        let cover_path: String = String::from(
            generate_library_image_path(
                settings_handle.clone(),
                &game.name,
                GameImageType::Cover,
            )
            .to_str()
            .unwrap(),
        );
        let artwork_path: String = String::from(
            generate_library_image_path(
                settings_handle,
                &game.name,
                GameImageType::Artwork,
            )
            .to_str()
            .unwrap(),
        );

        game.cover_path = cover_path;
        game.artwork_path = artwork_path;
    };

    return Ok(game);
}

/// Function to search steam store directly from Monarch client, skipping monarch-launcher.com
pub async fn find_game(state_handle: Arc<RwLock<MonarchState>>, name: &str) -> Result<Vec<MonarchGame>> {
    let mut target: String = String::from("https://store.steampowered.com/search/?term=");
    target.push_str(name);

    let response = monarch_http::client()
        .get(&target)
        .send()
        .await
        .with_context(|| "steam_client::find_game() -> ")?;

    let body = response.text()
        .await
        .with_context(|| "steam_client::find_game() -> ")?;

    let games = parse_steam_page(state_handle, &body).await;
    Ok(games)
}

/// Gets AppIDs and Links from Steam store search
async fn parse_steam_page(state_handle: Arc<RwLock<MonarchState>>, body: &str) -> Vec<MonarchGame> {
    let mut ids: Vec<String> = Vec::new();
    let mut links: Vec<String> = Vec::new();

    let game_selector = Selector::parse("a.search_result_row.ds_collapse_flag").unwrap(); // Has to be unwrap rn.

    for css_elem in Html::parse_document(body).select(&game_selector) {
        // Check for AppID
        if let Some(id) = css_elem.value().attr("data-ds-appid") {
            let id = id.to_string();

            // Skip duplicated appids: results are keyed by appid, and
            // duplicate ids would collide in the game browser.
            if ids.contains(&id) {
                continue;
            }

            // Check for link to steam page
            if let Some(link) = css_elem.value().attr("href") {
                ids.push(id);
                links.push(link.to_string());
            }
        }
    }

    parse_steam_ids(state_handle, &ids, true, false).await
}

/// Helper function to parse individual steam ids. Allows for concurrent parsing.
async fn parse_id_steampowered_com(
    state_handle: Arc<RwLock<MonarchState>>,
    id: String,
    is_cache: bool,
) -> Result<MonarchGame> {
    info!("Parsing {id} via Steam.");
    let target: String = format!("https://store.steampowered.com/api/appdetails?appids={id}");

    let game_info: String;
    // GET info from Steam servers
    match monarch_http::client().get(&target).send().await {
        Ok(response) => match response.text().await {
            Ok(body) => {
                game_info = body;
            }
            Err(e) => {
                warn!("steam_client::parse_steam_ids() warning! Failed to parse response body! | Err: {e}");
                bail!("Error when getting request body!");
            }
        },
        Err(e) => {
            error!("steam_client::parse_steam_ids() warning! Failed to get respnse from: {target} | Err: {e}");
            bail!("Error when running GET {target}");
        }
    }

    let game_json: Value = serde_json::from_str(&game_info).unwrap();
    let name: String = game_json[&id]["data"]["name"]
        .to_string()
        .trim_matches('"')
        .to_string();

    let store_url = format!("https://store.steampowered.com/app/{id}");
    let cover_url: String =
        format!("https://steamcdn-a.akamaihd.net/steam/apps/{id}/library_600x900_2x.jpg");

    
    let settings_handle = match state_handle.read() {
        Ok(state) => state.get_settings_ptr(),
        Err(e) => {
            bail!("steam_client::search_games() Failed to acquire read lock on state_handle! | Err: {e}")
        }
    };

    // Parse content into MonarchGame
    let cover_path = if is_cache {
        String::from(
            generate_cache_image_path(settings_handle.clone(), &name, GameImageType::Cover)
                .to_str()
                .unwrap(),
        )
    } else {
        String::from(
            generate_library_image_path(settings_handle, &name, GameImageType::Cover)
                .to_str()
                .unwrap(),
        )
    };
    let mut monarch_game = MonarchGame::new(&name, "", "steam", &id, &store_url, "", &cover_path);
    monarch_game.manually_generate_id(state_handle);
    // These games have no Monarch ID yet, so key them by their Steam appid.
    // Card hover/press events are keyed by `id`: leaving every result at the
    // `-1` default links all cards together (hovering one animates all and
    // pressing any opens the first result).
    monarch_game.id = id.clone();
    monarch_game.cover_url = cover_url;
    Ok(monarch_game)
}

#[derive(Deserialize)]
#[allow(unused)]
struct ProtonDbResults {
    #[serde(rename = "bestReportedTier")]
    best_reported_tier: String,

    confidence: String,
    score: f32,
    tier: String,
    total: i32,

    #[serde(rename = "trendingTier")]
    trending_tier: String,
}

/// Queries ProtonDB for game proton support rating
pub async fn get_protondb_rating(steam_appid: &str) -> Result<(String, String)> {
    let target: String =
        format!("https://www.protondb.com/api/v1/reports/summaries/{steam_appid}.json");
    let response = monarch_http::client().get(&target).send().await?;
    let repsonse_text: String = response.text().await?;

    let proton_rating: ProtonDbResults = serde_json::from_str(&repsonse_text)?;

    Ok((
        proton_rating.tier,
        format!("https://www.protondb.com/app/{steam_appid}"),
    ))
}
