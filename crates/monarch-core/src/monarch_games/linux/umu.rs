use anyhow::{bail, Context, Result};
use reqwest;
use serde::Deserialize;
use sqlx::SqlitePool;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
};
use tar::Archive;
use tracing::{debug, error, info, warn};

use crate::{
    monarch_games::{
        games::{CompatOptions, GameType},
        monarchgame::MonarchGame,
        LaunchCommand,
    },
    monarch_library::library,
    monarch_utils::{
        monarch_fs::{self, get_monarch_bins_path, get_monarch_home},
        monarch_settings::Settings,
        monarch_state::MonarchState,
        monarch_terminal,
    },
};

/// Environment variable names managed by Monarch's CompatOptions UI.
const MANAGED_ENV_KEYS: &[&str] = &[
    "PROTON_USE_WINED3D",
    "PROTON_NO_D3D12",
    "PROTON_NO_D3D11",
    "PROTON_NO_D3D10",
    "PROTON_USE_ESYNC",
    "PROTON_USE_FSYNC",
    "PROTON_USE_NTSYNC",
    "PROTON_NO_ESYNC",
    "PROTON_NO_FSYNC",
    "PROTON_NO_NTSYNC",
    "PROTON_ENABLE_NVAPI",
    "PROTON_USE_SECCOMP",
    "PROTON_USE_SDL",
    "PROTON_ENABLE_WAYLAND",
    "PROTON_USE_WAYLAND",
    "PROTON_USE_XALIA",
    "WINEPREFIX",
    "WINEDLLOVERRIDES",
    "WINEESYNC",
    "WINEFSYNC",
    "WINE_FULLSCREEN_FSR",
    "WINE_LARGE_ADDRESS_AWARE",
    "DXVK_HUD",
];

fn is_managed_env_key(key: &str) -> bool {
    MANAGED_ENV_KEYS.contains(&key)
}

#[derive(Debug, Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Debug, Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

/// Returns path to directory where Monarch stores its copy of the umu-launcher binary.
fn get_umu_dir() -> PathBuf {
    get_monarch_bins_path()
        .expect("Don't expect to crash")
        .join("umu")
}

/// Returns path to umu-launcher binary.
pub fn get_umu_exe() -> PathBuf {
    if let Some(p) = monarch_fs::find_linux_binary("umu-run") {
        return p;
    }
    get_umu_dir().join("umu-run")
}

/// For now a simple check to verify that umu-launcher exists.
pub fn umu_is_installed() -> bool {
    if monarch_fs::find_linux_binary("umu-run").is_some() {
        return true;
    }

    let umu_path = get_umu_dir();
    if !umu_path.exists() {
        return false;
    }
    get_umu_exe().exists()
}

pub fn remove_umu() -> Result<()> {
    if !umu_is_installed() {
        warn!("linux::remove_umu() Umu not found!");
        bail!("Umu not found!")
    }

    std::fs::remove_dir_all(&get_umu_dir())
        .with_context(|| "linux::remove_umu() Failed to remove_dir_all() | Err: ")
}

/// Installs the umu-launcher by downloading the binary to $MONARCH_HOME/umu/umu-run
pub fn install_umu(settings_handle: Arc<RwLock<Settings>>) -> Result<()> {
    if umu_is_installed() {
        bail!("linux::umu::install_umu() Failed to install umu-launcher! | Err: Umu path already exists.")
    }

    info!("Getting umu-launcher releases...");
    let umu_release_url: &str =
        "https://api.github.com/repos/Open-Wine-Components/umu-launcher/releases/latest";

    let client = reqwest::blocking::Client::new();
    let release_response = client
        .get(umu_release_url)
        .header("User-Agent", "Monarch/1.0")
        .send()?;

    let release_text: String = release_response.text()
        .with_context(|| "linux::umu::install_umu() Failed to get response text from umu-launcher release page! | Err: ")?;

    let release_data: Release = serde_json::from_str(&release_text).with_context(|| {
        "linux::umu::install_umu() Failed to parse response from umu-launcher release page! | Err: "
    })?;

    info!("Using release: {}", release_data.tag_name);

    let asset = release_data
        .assets
        .into_iter()
        .find(|a| a.name.contains("zipapp") && a.name.ends_with(".tar"))
        .ok_or("No matching asset found")
        .unwrap();

    info!("Downloading : {}", &asset.browser_download_url);

    let mut download_response =
        reqwest::blocking::get(&asset.browser_download_url).with_context(|| {
            format!(
                "linux::umu::install_umu() Failed to get response from {} | Err: ",
                &asset.browser_download_url
            )
        })?;
    let dest_path: PathBuf = get_monarch_home(settings_handle.clone()).join(asset.name);
    let mut dest = std::fs::File::create(&dest_path).with_context(|| {
        format!(
            "linux::umu::install_umu() Failed to create: {} | Err: ",
            get_umu_dir().display()
        )
    })?;

    info!("Writing umu-launcher to: {}...", dest_path.display());
    std::io::copy(&mut download_response, &mut dest)
        .with_context(|| "linux::umu::install_umu() Failed to copy response to file! | Err: ")?;

    info!("Unpacking: {}...", dest_path.display());
    let mut archive = Archive::new(std::fs::File::open(&dest_path).with_context(|| {
        format!(
            "linux::umu::install_umu() Failed to open {} | Err: ",
            dest_path.display()
        )
    })?);
    archive
        .unpack(get_monarch_home(settings_handle))
        .with_context(|| {
            format!(
                "linux::umu::install_umu() Failed to unpack {}! | Err: ",
                dest_path.display()
            )
        })?;

    info!("Finished downloading umu-launcher.");

    info!("Removing: {}...", dest_path.display());
    std::fs::remove_file(&dest_path).with_context(|| {
        format!(
            "linux::umu::install_umu() Failed to remove: {} | Err: ",
            dest_path.display()
        )
    })?;

    Ok(())
}

/// Executes the game using umu-launcher (or directly when Native) with all
/// configured compatibility options and user arguments.
pub async fn umu_run(game: &MonarchGame, state_handle: Arc<RwLock<MonarchState>>) -> Result<()> {
    let mut launch_command: LaunchCommand =
        generate_launch_command(&game, state_handle.clone(), None)
            .await
            .with_context(|| "linux::umu::umu_run() -> ")?;

    let is_native = game
        .compatibility
        .as_deref()
        .is_some_and(|c| c.trim().is_empty());

    if !is_native {
        // Add some extra env vars that help launching the game
        let store_arg = match game.get_store_name().as_str() {
            "epic" | "epicgames" => "egs".to_string(),
            _ => "none".to_string(),
        };

        let settings_handle = match state_handle.read() {
            Ok(state) => state.get_settings_ptr(),
            Err(e) => {
                bail!(
                    "linux::umu::umu_run() Failed to acquire read lock on state_handle! | Err: {e}"
                )
            }
        };

        let gameid_arg = format!("umu-{}", game.get_store_id());
        let prefix = monarch_fs::wine_prefix_dir(settings_handle, &gameid_arg);
        std::fs::create_dir_all(&prefix).with_context(|| {
            format!(
                "linux::umu::umu_run() Failed to create wine prefix {} | Err: ",
                prefix.display()
            )
        })?;

        let proton_path = game
            .compatibility
            .as_deref()
            .filter(|c| !c.trim().is_empty())
            .unwrap_or("GE-Proton")
            .to_string();

        let extra_env: [(String, String); 7] = [
            ("PROTONPATH".to_string(), proton_path),
            ("GAMEID".to_string(), gameid_arg.clone()),
            ("STORE".to_string(), store_arg),
            (
                "WINEPREFIX".to_string(),
                prefix.to_string_lossy().to_string(),
            ),
            (
                "STEAM_COMPAT_DATA_PATH".to_string(),
                prefix.to_string_lossy().to_string(),
            ),
            (
                "STEAM_COMPAT_INSTALL_PATH".to_string(),
                launch_command.work_dir.clone(),
            ),
            (
                "WINEDLLOVERRIDES".to_string(),
                "winemenubuilder.exe=d".to_string(),
            ),
        ];

        for (k, v) in extra_env {
            // Don't override user overriden vars
            if launch_command.env.contains_key(&k) {
                continue;
            }
            launch_command.env.insert(k, v);
        }

        launch_command
            .env
            .entry("LD_PRELOAD".to_string())
            .or_default();
    }

    debug!("Working dir: {}", &launch_command.work_dir);
    debug!("Env vars: {:?}", launch_command.env);
    debug!("Launch command: {}", &launch_command.command);

    let rx = monarch_terminal::spawn_terminal(
        launch_command.command,
        launch_command.env,
        Some(launch_command.work_dir),
    );

    if let Err(e) = rx.await {
        error!("linux::umu::umu_run() Terminal command failed! | Err: {e}");
    }

    Ok(())
}

/// Generate the launch command for a given MonarchGame.
/// Abstracted to be used both internally for launching
/// as well as displaying the launch command to the user.
pub async fn generate_launch_command(
    game_ref: &MonarchGame,
    state_handle: Arc<RwLock<MonarchState>>,
    exe_path: Option<&str>,
) -> Result<LaunchCommand> {
    // Clone to not do any permanent changes to game, even when just running
    // this function to generate a user-readable launch command.
    let mut game: MonarchGame = game_ref.clone();

    // Use user specified compat layer *or* default to Proton-GE
    let compatibility: &str = match &game_ref.compatibility {
        Some(compat) => compat,
        None => "Proton-GE-Latest",
    };
    info!("Compatibility layer set: {compatibility}");

    let exe = PathBuf::from(game.executable_path.as_ref().ok_or_else(|| {
        anyhow::anyhow!(
            "linux::umu::umu_run() No executable path set for {}",
            game.name
        )
    })?);
    if !exe.is_file() {
        bail!("Executable not found: {}", exe.display());
    }

    let db_pool: Arc<SqlitePool>;

    match state_handle.read() {
        Ok(state) => {
            db_pool = state.get_db_pool_arc();
        }
        Err(e) => {
            bail!("linux::umu::umu_run() Failed to acquire lock on state_handle! | Err: {e}");
        }
    }

    let work_dir = resolve_install_dir(&game, &exe);
    let (work_dir, exe) = ensure_wine_safe_game_paths(&mut game, work_dir, exe, db_pool).await?;

    let exe_arg: String = match exe_path {
        Some(path) => path.to_string(),
        None => monarch_fs::relative_launch_exe_arg(&exe, &work_dir),
    };

    let full_cmd = build_launch_command_string(
        &exe_arg,
        game.compatibility.as_deref(),
        game.compatibility_opts.as_ref(),
        game.launch_args.as_deref(),
        game.env_args.as_deref(),
    );

    let (mut env, mut command) = split_env_and_command(&full_cmd);
    if command.is_empty() {
        let is_native = game
            .compatibility
            .as_deref()
            .is_some_and(|c| c.trim().is_empty());
        let umu: PathBuf = get_umu_exe();
        command = if is_native {
            exe_arg
        } else {
            format!("{} {}", umu.display(), exe_arg)
        };
    }

    // Legacy env_args support if present
    apply_env_args(&mut env, game.env_args.as_deref());

    Ok(LaunchCommand {
        command,
        work_dir: work_dir.to_string_lossy().to_string(),
        env,
    })
}

/// Extract custom user tokens from an existing launch command string so they
/// can be preserved when regenerating the command from `CompatOptions`.
#[derive(Default, Debug)]
struct CustomUserTokens {
    env_tokens: Vec<(String, String)>,
    custom_gamescope_args: Vec<String>,
    custom_gamemode_args: Vec<String>,
    custom_wrappers: Vec<String>,
    trailing_game_args: Vec<String>,
}

fn is_env_assignment(token: &str) -> Option<(&str, &str)> {
    let (k, v) = token.split_once('=')?;
    if !k.is_empty()
        && k.chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        Some((k, v))
    } else {
        None
    }
}

/// Tokenizes a command string while respecting single and double quotes.
pub fn tokenize_command(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut chars = input.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '\'' if !in_double => {
                in_single = !in_single;
                current.push(c);
            }
            '"' if !in_single => {
                in_double = !in_double;
                current.push(c);
            }
            '\\' if !in_single => {
                current.push(c);
                if let Some(next_c) = chars.next() {
                    current.push(next_c);
                }
            }
            c if c.is_whitespace() && !in_single && !in_double => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(c),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn unquote_token(s: &str) -> String {
    let s = s.trim();
    if (s.starts_with('"') && s.ends_with('"') && s.len() >= 2)
        || (s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2)
    {
        s[1..s.len() - 1].to_string()
    } else {
        s.to_string()
    }
}

fn is_runner_or_exe_token(token: &str, exe_arg: &str) -> bool {
    let clean = unquote_token(token);
    if clean == "umu-run" || clean.ends_with("/umu-run") {
        return true;
    }
    let clean_exe = unquote_token(exe_arg);
    if !clean_exe.is_empty() {
        if clean == clean_exe {
            return true;
        }
        let token_file = Path::new(&clean).file_name().and_then(|s| s.to_str());
        let exe_file = Path::new(&clean_exe).file_name().and_then(|s| s.to_str());
        if token_file.is_some() && token_file == exe_file {
            return true;
        }
    }
    if clean.starts_with("./")
        || clean.ends_with(".exe")
        || clean.ends_with(".x86_64")
        || clean.ends_with(".sh")
        || clean.ends_with(".bin")
        || clean.ends_with(".app")
    {
        return true;
    }
    false
}

fn extract_custom_user_tokens(
    existing_cmd: Option<&str>,
    legacy_env: Option<&str>,
    exe_arg: &str,
) -> CustomUserTokens {
    let mut out = CustomUserTokens::default();

    // First include any unknown env tokens from legacy env_args
    if let Some(env_str) = legacy_env {
        for tok in tokenize_command(env_str) {
            if let Some((k, v)) = is_env_assignment(&tok) {
                let clean_v = unquote_token(v);
                if !is_managed_env_key(k) && !out.env_tokens.iter().any(|(ek, _)| ek == k) {
                    out.env_tokens.push((k.to_string(), clean_v));
                }
            }
        }
    }

    let Some(cmd_str) = existing_cmd else {
        return out;
    };
    let cmd_str = cmd_str.trim();
    if cmd_str.is_empty() || cmd_str == "No executable (launches via external launcher)" {
        return out;
    }

    let tokens = tokenize_command(cmd_str);
    if tokens.is_empty() {
        return out;
    }

    // Check if the command actually contains a runner or executable token.
    // If not, it's a pure args/env string (e.g. from older saved launch_args).
    let has_runner_or_exe = tokens.iter().any(|t| is_runner_or_exe_token(t, exe_arg));

    if !has_runner_or_exe {
        let mut idx = 0;
        while idx < tokens.len() {
            if let Some((k, v)) = is_env_assignment(&tokens[idx]) {
                let clean_v = unquote_token(v);
                if !is_managed_env_key(k) {
                    if let Some(existing) = out.env_tokens.iter_mut().find(|(ek, _)| ek == k) {
                        existing.1 = clean_v;
                    } else {
                        out.env_tokens.push((k.to_string(), clean_v));
                    }
                }
                idx += 1;
            } else {
                break;
            }
        }
        for tok in &tokens[idx..] {
            out.trailing_game_args.push(tok.clone());
        }
        return out;
    }

    // Parse full command structure:
    // 1. Leading KEY=VALUE env assignments
    let mut idx = 0;
    while idx < tokens.len() {
        if let Some((k, v)) = is_env_assignment(&tokens[idx]) {
            let clean_v = unquote_token(v);
            if !is_managed_env_key(k) {
                if let Some(existing) = out.env_tokens.iter_mut().find(|(ek, _)| ek == k) {
                    existing.1 = clean_v;
                } else {
                    out.env_tokens.push((k.to_string(), clean_v));
                }
            }
            idx += 1;
        } else {
            break;
        }
    }

    // 2. Wrappers before runner/exe
    while idx < tokens.len() && !is_runner_or_exe_token(&tokens[idx], exe_arg) {
        let tok = &tokens[idx];
        if tok == "gamescope" {
            idx += 1;
            while idx < tokens.len() && tokens[idx] != "--" && !is_runner_or_exe_token(&tokens[idx], exe_arg) {
                let gs_tok = &tokens[idx];
                match gs_tok.as_str() {
                    "-W" | "-H" | "-r" => {
                        idx += 2; // Skip managed flag and its value
                    }
                    "--hdr-enabled"
                    | "--expose-wayland"
                    | "--adaptive-sync"
                    | "--force-grab-cursor"
                    | "--mangoapp" => {
                        idx += 1; // Skip managed boolean flag
                    }
                    _ => {
                        out.custom_gamescope_args.push(gs_tok.clone());
                        idx += 1;
                    }
                }
            }
            if idx < tokens.len() && tokens[idx] == "--" {
                idx += 1;
            }
        } else if tok == "gamemoderun" {
            idx += 1;
            while idx < tokens.len()
                && tokens[idx] != "gamescope"
                && tokens[idx] != "mangohud"
                && !is_runner_or_exe_token(&tokens[idx], exe_arg)
            {
                if tokens[idx].starts_with('-') {
                    out.custom_gamemode_args.push(tokens[idx].clone());
                    idx += 1;
                    // If the flag takes a value (not another wrapper/runner/flag), include it
                    if idx < tokens.len()
                        && !tokens[idx].starts_with('-')
                        && tokens[idx] != "gamescope"
                        && tokens[idx] != "mangohud"
                        && !is_runner_or_exe_token(&tokens[idx], exe_arg)
                    {
                        out.custom_gamemode_args.push(tokens[idx].clone());
                        idx += 1;
                    }
                } else {
                    break;
                }
            }
        } else if tok == "mangohud" {
            idx += 1;
        } else {
            out.custom_wrappers.push(tok.clone());
            idx += 1;
        }
    }

    // 3. Skip runner (umu-run) and exe
    if idx < tokens.len() {
        let clean = unquote_token(&tokens[idx]);
        if clean == "umu-run" || clean.ends_with("/umu-run") {
            idx += 1;
        }
        // Now skip the executable token itself
        if idx < tokens.len() {
            idx += 1;
        }
    }

    // 4. Everything remaining is trailing user game args
    while idx < tokens.len() {
        out.trailing_game_args.push(tokens[idx].clone());
        idx += 1;
    }

    out
}

/// Synchronize known flags from a user-edited launch command string back into
/// `CompatOptions`, so if the user manually adds or removes a known flag in the
/// text input, `CompatOptions` reflects it too.
pub fn sync_compat_options_from_command(command: &str, opts: &mut CompatOptions) {
    let tokens = tokenize_command(command);
    if tokens.is_empty() {
        return;
    }

    // Reset managed env flags and re-read from command
    opts.proton_use_wined3d = false;
    opts.proton_no_d3d12 = false;
    opts.proton_no_d3d11 = false;
    opts.proton_no_d3d10 = false;
    opts.proton_use_esync = false;
    opts.proton_use_fsync = false;
    opts.proton_use_ntsync = false;
    opts.proton_no_esync = false;
    opts.proton_no_fsync = false;
    opts.proton_no_ntsync = false;
    opts.proton_enable_nvapi = false;
    opts.proton_use_seccomp = false;
    opts.proton_use_sdl = false;
    opts.proton_enable_wayland = false;
    opts.proton_use_wayland = false;
    opts.proton_use_xalia = false;
    opts.wine_prefix.clear();
    opts.wine_dll_overrides.clear();
    opts.wine_esync = false;
    opts.wine_fsync = false;
    opts.wine_fullscreen_fsr = false;
    opts.wine_large_address_aware = false;
    opts.dxvk_hud = false;

    opts.gamemoderun = false;
    opts.gamescope_enable = false;
    opts.gamescope_width.clear();
    opts.gamescope_height.clear();
    opts.gamescope_refresh.clear();
    opts.gamescope_hdr = false;
    opts.gamescope_expose_wayland = false;
    opts.gamescope_vrr = false;
    opts.gamescope_force_grab_cursor = false;
    opts.mango_hud = false;

    let mut idx = 0;
    while idx < tokens.len() {
        if let Some((k, v)) = is_env_assignment(&tokens[idx]) {
            let val = unquote_token(v);
            let on = val != "0" && !val.is_empty();
            match k {
                "PROTON_USE_WINED3D" => opts.proton_use_wined3d = on,
                "PROTON_NO_D3D12" => opts.proton_no_d3d12 = on,
                "PROTON_NO_D3D11" => opts.proton_no_d3d11 = on,
                "PROTON_NO_D3D10" => opts.proton_no_d3d10 = on,
                "PROTON_USE_ESYNC" => opts.proton_use_esync = on,
                "PROTON_USE_FSYNC" => opts.proton_use_fsync = on,
                "PROTON_USE_NTSYNC" => opts.proton_use_ntsync = on,
                "PROTON_NO_ESYNC" => opts.proton_no_esync = on,
                "PROTON_NO_FSYNC" => opts.proton_no_fsync = on,
                "PROTON_NO_NTSYNC" => opts.proton_no_ntsync = on,
                "PROTON_ENABLE_NVAPI" => opts.proton_enable_nvapi = on,
                "PROTON_USE_SECCOMP" => opts.proton_use_seccomp = on,
                "PROTON_USE_SDL" => opts.proton_use_sdl = on,
                "PROTON_ENABLE_WAYLAND" => opts.proton_enable_wayland = on,
                "PROTON_USE_WAYLAND" => opts.proton_use_wayland = on,
                "PROTON_USE_XALIA" => opts.proton_use_xalia = on,
                "WINEPREFIX" => opts.wine_prefix = val,
                "WINEDLLOVERRIDES" => opts.wine_dll_overrides = val,
                "WINEESYNC" => opts.wine_esync = on,
                "WINEFSYNC" => opts.wine_fsync = on,
                "WINE_FULLSCREEN_FSR" => opts.wine_fullscreen_fsr = on,
                "WINE_LARGE_ADDRESS_AWARE" => opts.wine_large_address_aware = on,
                "DXVK_HUD" => opts.dxvk_hud = on,
                _ => {}
            }
            idx += 1;
        } else {
            break;
        }
    }

    while idx < tokens.len() {
        match tokens[idx].as_str() {
            "gamescope" => {
                opts.gamescope_enable = true;
                idx += 1;
                while idx < tokens.len() && tokens[idx] != "--" {
                    match tokens[idx].as_str() {
                        "-W" if idx + 1 < tokens.len() => {
                            opts.gamescope_width = tokens[idx + 1].clone();
                            idx += 2;
                        }
                        "-H" if idx + 1 < tokens.len() => {
                            opts.gamescope_height = tokens[idx + 1].clone();
                            idx += 2;
                        }
                        "-r" if idx + 1 < tokens.len() => {
                            opts.gamescope_refresh = tokens[idx + 1].clone();
                            idx += 2;
                        }
                        "--hdr-enabled" => {
                            opts.gamescope_hdr = true;
                            idx += 1;
                        }
                        "--expose-wayland" => {
                            opts.gamescope_expose_wayland = true;
                            idx += 1;
                        }
                        "--adaptive-sync" => {
                            opts.gamescope_vrr = true;
                            idx += 1;
                        }
                        "--force-grab-cursor" => {
                            opts.gamescope_force_grab_cursor = true;
                            idx += 1;
                        }
                        "--mangoapp" => {
                            opts.mango_hud = true;
                            idx += 1;
                        }
                        _ => idx += 1,
                    }
                }
            }
            "gamemoderun" => {
                opts.gamemoderun = true;
                idx += 1;
            }
            "mangohud" => {
                opts.mango_hud = true;
                idx += 1;
            }
            _ => idx += 1,
        }
    }
}

/// Builds the complete launch command string from `CompatOptions`, compatibility
/// layer, executable argument, and any existing command string (preserving
/// unknown user env vars, custom wrapper flags, and trailing game arguments).
pub fn build_launch_command_string(
    exe_arg: &str,
    compatibility: Option<&str>,
    compat_opts: Option<&CompatOptions>,
    existing_command: Option<&str>,
    legacy_env_args: Option<&str>,
) -> String {
    let custom = extract_custom_user_tokens(existing_command, legacy_env_args, exe_arg);

    let default_opts = CompatOptions::default();
    let opts = compat_opts.unwrap_or(&default_opts);

    let mut env_parts: Vec<String> = Vec::new();
    let mut push_env = |k: &str, v: &str| {
        if v.chars().any(|c| c.is_whitespace()) {
            env_parts.push(format!(r#"{k}="{v}""#));
        } else {
            env_parts.push(format!("{k}={v}"));
        }
    };

    if opts.proton_use_wined3d {
        push_env("PROTON_USE_WINED3D", "1");
    }
    if opts.proton_no_d3d12 {
        push_env("PROTON_NO_D3D12", "1");
    }
    if opts.proton_no_d3d11 {
        push_env("PROTON_NO_D3D11", "1");
    }
    if opts.proton_no_d3d10 {
        push_env("PROTON_NO_D3D10", "1");
    }
    if opts.proton_use_esync {
        push_env("PROTON_USE_ESYNC", "1");
    }
    if opts.proton_use_fsync {
        push_env("PROTON_USE_FSYNC", "1");
    }
    if opts.proton_use_ntsync {
        push_env("PROTON_USE_NTSYNC", "1");
    }
    if opts.proton_no_esync {
        push_env("PROTON_NO_ESYNC", "1");
    }
    if opts.proton_no_fsync {
        push_env("PROTON_NO_FSYNC", "1");
    }
    if opts.proton_no_ntsync {
        push_env("PROTON_NO_NTSYNC", "1");
    }
    if opts.proton_enable_nvapi {
        push_env("PROTON_ENABLE_NVAPI", "1");
    }
    if opts.proton_use_seccomp {
        push_env("PROTON_USE_SECCOMP", "1");
    }
    if opts.proton_use_sdl {
        push_env("PROTON_USE_SDL", "1");
    }
    if opts.proton_enable_wayland {
        push_env("PROTON_ENABLE_WAYLAND", "1");
    }
    if opts.proton_use_wayland {
        push_env("PROTON_USE_WAYLAND", "1");
    }
    if opts.proton_use_xalia {
        push_env("PROTON_USE_XALIA", "1");
    }
    if !opts.wine_prefix.trim().is_empty() {
        push_env("WINEPREFIX", opts.wine_prefix.trim());
    }
    if !opts.wine_dll_overrides.trim().is_empty() {
        push_env("WINEDLLOVERRIDES", opts.wine_dll_overrides.trim());
    }
    if opts.wine_esync {
        push_env("WINEESYNC", "1");
    }
    if opts.wine_fsync {
        push_env("WINEFSYNC", "1");
    }
    if opts.wine_fullscreen_fsr {
        push_env("WINE_FULLSCREEN_FSR", "1");
    }
    if opts.wine_large_address_aware {
        push_env("WINE_LARGE_ADDRESS_AWARE", "1");
    }
    if opts.dxvk_hud {
        push_env("DXVK_HUD", "1");
    }

    // Preserve unknown user env variables
    for (k, v) in &custom.env_tokens {
        push_env(k, v);
    }

    // Base command: runner + executable
    let is_native = compatibility.is_some_and(|c| c.trim().is_empty());
    let umu = get_umu_exe();
    let mut cmd_parts: Vec<String> = Vec::new();

    if opts.gamescope_enable {
        cmd_parts.push("gamescope".to_string());
        if !opts.gamescope_width.trim().is_empty() {
            cmd_parts.push("-W".to_string());
            cmd_parts.push(opts.gamescope_width.trim().to_string());
        }
        if !opts.gamescope_height.trim().is_empty() {
            cmd_parts.push("-H".to_string());
            cmd_parts.push(opts.gamescope_height.trim().to_string());
        }
        if !opts.gamescope_refresh.trim().is_empty() {
            cmd_parts.push("-r".to_string());
            cmd_parts.push(opts.gamescope_refresh.trim().to_string());
        }
        if opts.gamescope_hdr {
            cmd_parts.push("--hdr-enabled".to_string());
        }
        if opts.gamescope_expose_wayland {
            cmd_parts.push("--expose-wayland".to_string());
        }
        if opts.gamescope_vrr {
            cmd_parts.push("--adaptive-sync".to_string());
        }
        if opts.gamescope_force_grab_cursor {
            cmd_parts.push("--force-grab-cursor".to_string());
        }
        if opts.mango_hud {
            cmd_parts.push("--mangoapp".to_string());
        }
        cmd_parts.extend(custom.custom_gamescope_args);
        cmd_parts.push("--".to_string());
    }

    if opts.mango_hud && !opts.gamescope_enable {
        cmd_parts.push("mangohud".to_string());
    }

    if opts.gamemoderun {
        cmd_parts.push("gamemoderun".to_string());
        cmd_parts.extend(custom.custom_gamemode_args);
    }

    cmd_parts.extend(custom.custom_wrappers);

    if !is_native {
        cmd_parts.push(umu.display().to_string());
    }
    if !exe_arg.is_empty() {
        cmd_parts.push(format!("'{}'", exe_arg.to_string()));
    }

    cmd_parts.extend(custom.trailing_game_args);

    let mut all_parts = env_parts;
    all_parts.extend(cmd_parts);
    all_parts.join(" ")
}

/// Splits a full command string into leading environment variable assignments
/// (`HashMap<String, String>`) and the remaining executable command string.
pub fn split_env_and_command(full_command: &str) -> (HashMap<String, String>, String) {
    let mut env = HashMap::new();
    let tokens = tokenize_command(full_command);
    let mut idx = 0;

    while idx < tokens.len() {
        if let Some((k, v)) = is_env_assignment(&tokens[idx]) {
            env.insert(k.to_string(), unquote_token(v));
            idx += 1;
        } else {
            break;
        }
    }

    let remaining = tokens[idx..].join(" ");
    (env, remaining)
}

/// Extract only the trailing game arguments (after the executable) and leading
/// environment variables from a launch command string.
pub fn extract_env_and_trailing_args(
    full_command: Option<&str>,
    legacy_env: Option<&str>,
    exe_arg: &str,
) -> (HashMap<String, String>, Vec<String>) {
    let (mut env, _) = split_env_and_command(full_command.unwrap_or_default());
    apply_env_args(&mut env, legacy_env);
    let custom = extract_custom_user_tokens(full_command, legacy_env, exe_arg);
    (env, custom.trailing_game_args)
}

/// Resolve the on-disk install directory for a game.
fn resolve_install_dir(game: &MonarchGame, exe: &Path) -> PathBuf {
    let recorded = game.properties.install_dir.trim();
    if !recorded.is_empty() && recorded != "Error" {
        let path = PathBuf::from(recorded);
        if path.is_dir() {
            return path;
        }
    }
    exe.parent().map(Path::to_path_buf).unwrap_or_default()
}

/// Rename the install folder when needed for Wine, then update the game record.
async fn ensure_wine_safe_game_paths(
    game: &mut MonarchGame,
    install_dir: PathBuf,
    exe: PathBuf,
    db_pool: Arc<SqlitePool>,
) -> Result<(PathBuf, PathBuf)> {
    let Some(safe_dir) = monarch_fs::ensure_wine_safe_install_dir(&install_dir)? else {
        return Ok((install_dir, exe));
    };

    let rel_exe = exe
        .strip_prefix(&install_dir)
        .unwrap_or(Path::new(exe.file_name().unwrap_or_default()));
    let safe_exe = safe_dir.join(rel_exe);

    game.properties.install_dir = safe_dir.to_string_lossy().to_string();
    game.executable_path = Some(safe_exe.to_string_lossy().to_string());

    if let Err(e) = library::update_game_properties_in_db(db_pool, game).await {
        error!("linux::umu::ensure_wine_safe_game_paths() Failed to persist renamed install paths | Err: {e}");
    }

    Ok((safe_dir, safe_exe))
}

/// Parses an env-args string like "PROTON_ENABLE_WAYLAND=1 MANGOHUD_CONFIG=fps"
/// and inserts every assignment into `env`.
fn apply_env_args(env: &mut HashMap<String, String>, env_args: Option<&str>) {
    let Some(env_args) = env_args else {
        return;
    };

    for token in tokenize_command(env_args) {
        if let Some((key, value)) = is_env_assignment(&token) {
            env.insert(key.to_string(), unquote_token(value));
        }
    }
}
