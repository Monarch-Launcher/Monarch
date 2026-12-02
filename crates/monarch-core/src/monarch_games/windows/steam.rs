use anyhow::{Context, Result};
use reqwest::Response;
use std::fs;
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, RwLock};
use tracing::{error, info};
use zip::ZipArchive;

use crate::monarch_games::monarchgame::MonarchGame;
use crate::monarch_games::steam_client::parse_steam_ids;
use crate::monarch_utils::monarch_fs::{create_dir, get_monarch_home, path_exists};
use crate::monarch_utils::monarch_settings::Settings;
use crate::monarch_utils::monarch_state::MonarchState;
use crate::monarch_utils::monarch_vdf;
use crate::monarch_utils::monarch_winreg::is_installed;

/*
* SteamCMD related code.
*
* Monarchs way of handling steam games managed by Monarch itself.
*/

/// Installs SteamCMD for user in \%appdata%\monarch\
pub async fn install_steamcmd(settings_handle: Arc<RwLock<Settings>>) -> Result<()> {
    let steamcmd_path: PathBuf = get_steamcmd_dir(settings_handle);

    // Verify that steamcmd path has to be created
    if !path_exists(&steamcmd_path) {
        create_dir(&steamcmd_path).with_context(|| "windows::steam::install_steamcmd() -> ")?;
    }

    // Generate filenames
    let steamcmd_zip: PathBuf = steamcmd_path.join("steamcmd.zip");
    let steamcmd_folder: PathBuf = steamcmd_path.join("steamcmd");

    // Download steamcmd
    let download_url: &str = "https://steamcdn-a.akamaihd.net/client/installer/steamcmd.zip";
    let response: Response = crate::monarch_utils::monarch_http::download_client()
        .get(download_url)
        .send()
        .await
        .with_context(|| {
            format!(
                "windows::steam::install_steamcmd() error occured running reqwest::get({}) | Err: ",
                download_url
            )
        })?;
    let mut file: File = File::create(&steamcmd_zip)?;
    let bytes = response.bytes().await.with_context(|| {
        "windows::steam::install_steamcmd() error while reading response.bytes()! | Err"
    })?;
    file.write_all(&bytes).with_context(|| {
        format!(
            "windows::steam::install_steamcmd() error writing content to file: {} | Err",
            steamcmd_zip.display()
        )
    })?;

    // Unzip and copy steamcmd to correct directory
    let zip_file = File::open(&steamcmd_zip)
        .with_context(|| format!("Failed to open zip file: {}", steamcmd_zip.display()))?;
    let mut archive = ZipArchive::new(zip_file)
        .with_context(|| format!("Failed to read zip archive: {}", steamcmd_zip.display()))?;

    if !steamcmd_folder.exists() {
        fs::create_dir_all(&steamcmd_folder).with_context(|| {
            format!("Failed to create directory: {}", steamcmd_folder.display())
        })?;
    }

    for i in 0..archive.len() {
        let mut file = archive
            .by_index(i)
            .with_context(|| format!("Failed to access file in zip at index {}", i))?;
        let outpath = steamcmd_folder.join(file.name());

        if file.name().ends_with('/') {
            fs::create_dir_all(&outpath)
                .with_context(|| format!("Failed to create directory: {}", outpath.display()))?;
        } else {
            if let Some(parent) = outpath.parent() {
                if !parent.exists() {
                    fs::create_dir_all(parent).with_context(|| {
                        format!("Failed to create directory: {}", parent.display())
                    })?;
                }
            }
            let mut outfile = File::create(&outpath)
                .with_context(|| format!("Failed to create file: {}", outpath.display()))?;
            std::io::copy(&mut file, &mut outfile)
                .with_context(|| format!("Failed to write file: {}", outpath.display()))?;
        }
    }

    Ok(())
}

/// Windows specific function for creating path to \%appdata%\Monarch\SteamCMD\
fn get_steamcmd_dir(settings_handle: Arc<RwLock<Settings>>) -> PathBuf {
    get_monarch_home(settings_handle).join("SteamCMD")
}

/// Returns path to the SteamCMD binary used in SteamCMD commands
pub fn get_steamcmd_exe(settings_handle: Arc<RwLock<Settings>>) -> PathBuf {
    get_steamcmd_dir(settings_handle)
        .join("steamcmd")
        .join("steamcmd.exe")
}

/// Returns whether or not SteamCMD is installed
pub fn steamcmd_is_installed(settings_handle: Arc<RwLock<Settings>>) -> bool {
    get_steamcmd_exe(settings_handle).exists()
}

/// Runs specified command via SteamCMD and waits for it to finish
/// before returning.
pub async fn steamcmd_command(
    settings_handle: Arc<RwLock<Settings>>,
    args: Vec<&str>,
) -> Result<()> {
    let mut path: PathBuf = get_steamcmd_dir(settings_handle);
    path.push("steamcmd");
    path.push("steamcmd.exe");
    let _args_string: String = args.iter().map(|arg| format!("{arg} ")).collect::<String>();

    /*
       run_in_terminal(
           handle,
           &format!("{} {}", path.display(), args_string),
           None,
           None,
       )
       .await
       .with_context(|| "windows::steam::steamcmd_command() -> ")?;
    */

    Ok(())
}

/*
 * Steam related code.
 *
 * Used to recognize and interact with preinstalled Steam games on users PC.
*/

/// Returns whether or not Steam launcher is installed
pub fn steam_is_installed() -> bool {
    return is_installed(r"Valve\Steam");
}

/// Finds local steam library installed on current system
pub async fn get_library(state_handle: Arc<RwLock<MonarchState>>) -> Vec<MonarchGame> {
    if !steam_is_installed() {
        info!("Steam not installed! Skipping...");
        return Vec::new();
    }

    let path = get_default_libraryfolders_location().unwrap();
    match monarch_vdf::parse_library_file(&path) {
        Ok(found_games) => {
            return parse_steam_ids(state_handle, &found_games, false, true).await
        }
        Err(e) => {
            error!("{:#}", e);
            vec![]
        }
    }
}

/// Returns default path used by steam on Windows systems
/// Currently returns a result to match the definition of the linux function.
pub fn get_default_location() -> Result<PathBuf> {
    Ok(PathBuf::from("C:\\Program Files (x86)\\Steam\\")) // Add path to libraryfolders.vdf
}

/// Returns default path to libraryfolders.vdf used by steam on Windows systems
/// Currently returns a result to match the definition of the linux function.
pub fn get_default_libraryfolders_location() -> Result<PathBuf> {
    let path: PathBuf = get_default_location().unwrap();
    Ok(path.join("steamapps\\libraryfolders.vdf")) // Add path to libraryfolders.vdf
}

/// Runs specified command via Steam
pub fn run_command(args: &str) -> Result<()> {
    Command::new("powershell.exe")
        .arg("start")
        .arg(args)
        .spawn()
        .with_context(|| {
            format!(
                "windows::steam::run_command() failed! Failed to run Steam command {args} | Err"
            )
        })?;

    Ok(())
}
