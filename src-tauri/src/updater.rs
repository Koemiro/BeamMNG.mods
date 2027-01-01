use once_cell::sync::Lazy;
use serde::{Deserialize, Serialize};
use std::env;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::process::Command;
use std::sync::Mutex;
use std::thread;
use std::time::Duration;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const LATEST_RELEASE_API: &str = "https://api.github.com/repos/Koemiro/BeamMNG.mods/releases/latest";
const USER_AGENT: &str = "BeamMNG.Mods-Updater/1.3";

#[derive(Debug, Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    size: u64,
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub release_url: String,
    pub notes: String,
    pub asset_name: String,
    pub asset_url: String,
    pub asset_size: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProgress {
    pub status: String, // "idle" | "downloading" | "applying" | "done" | "error"
    pub downloaded: u64,
    pub total: u64,
    pub error: String,
    pub version: String,
}

impl Default for UpdateProgress {
    fn default() -> Self {
        Self {
            status: "idle".to_string(),
            downloaded: 0,
            total: 0,
            error: String::new(),
            version: String::new(),
        }
    }
}

static UPDATE_STATE: Lazy<Mutex<UpdateProgress>> =
    Lazy::new(|| Mutex::new(UpdateProgress::default()));

fn parse_version(v: &str) -> Vec<u32> {
    v.trim()
        .trim_start_matches(|c| c == 'v' || c == 'V')
        .split('.')
        .filter_map(|part| {
            let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
            digits.parse::<u32>().ok()
        })
        .collect()
}

fn is_newer(latest: &str, current: &str) -> bool {
    let mut a = parse_version(latest);
    let mut b = parse_version(current);
    let max_len = a.len().max(b.len());
    a.resize(max_len, 0);
    b.resize(max_len, 0);
    a > b
}

pub fn get_progress() -> UpdateProgress {
    UPDATE_STATE
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default()
}

pub fn check_for_updates() -> Result<UpdateCheckResult, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(15))
        .build();
    let res = agent
        .get(LATEST_RELEASE_API)
        .set("User-Agent", USER_AGENT)
        .set("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("Не удалось проверить обновления: {}", e))?;

    let text = res
        .into_string()
        .map_err(|e| format!("Ошибка чтения ответа GitHub: {}", e))?;
    let release: GhRelease = serde_json::from_str(&text)
        .map_err(|e| format!("Ошибка разбора JSON GitHub: {}", e))?;

    let latest = release.tag_name.clone();
    let has_update = is_newer(&latest, CURRENT_VERSION);

    // Prefer direct .exe asset so no external 7-Zip binary is needed on the user's PC
    let exe_asset = release
        .assets
        .iter()
        .find(|a| a.name.to_lowercase().ends_with(".exe"));

    let (asset_name, asset_url, asset_size) = match exe_asset {
        Some(a) => (a.name.clone(), a.browser_download_url.clone(), a.size),
        None => (String::new(), String::new(), 0),
    };

    Ok(UpdateCheckResult {
        current_version: format!("V{}", CURRENT_VERSION),
        latest_version: latest,
        has_update,
        release_url: release.html_url,
        notes: release.body,
        asset_name,
        asset_url,
        asset_size,
    })
}

pub fn start_self_update(download_url: String, target_version: String) -> Result<UpdateProgress, String> {
    if !download_url.starts_with("https://github.com/Koemiro/BeamMNG.mods/releases/download/") {
        return Err("Недопустимый источник обновления".to_string());
    }

    {
        let mut g = UPDATE_STATE.lock().map_err(|_| "Lock error")?;
        if g.status == "downloading" || g.status == "applying" {
            return Ok(g.clone());
        }
        *g = UpdateProgress {
            status: "downloading".to_string(),
            downloaded: 0,
            total: 0,
            error: String::new(),
            version: target_version,
        };
    }

    let initial = get_progress();

    thread::spawn(move || {
        let run: Result<(), String> = (|| {
            let current_exe = env::current_exe().map_err(|e| format!("Не удалось определить путь exe: {}", e))?;
            let exe_dir = current_exe
                .parent()
                .ok_or_else(|| "Не найдена папка программы".to_string())?;
            let new_exe = exe_dir.join("BeamMNG.Mods.new.exe");
            // Ensure target folder is writable before downloading ~10 MB
            File::create(&new_exe)
                .map_err(|_| "Нет прав на запись в папку программы. Перенесите BeamMNG.Mods.exe из Program Files в обычную папку.".to_string())?;
            let _ = fs::remove_file(&new_exe);

            let agent = ureq::AgentBuilder::new()
                .timeout(Duration::from_secs(300))
                .redirects(5)
                .build();

            let res = agent
                .get(&download_url)
                .set("User-Agent", USER_AGENT)
                .call()
                .map_err(|e| format!("Ошибка загрузки обновления: {}", e))?;

            let total: u64 = res
                .header("content-length")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);

            if let Ok(mut g) = UPDATE_STATE.lock() {
                g.total = total;
            }

            let mut reader = res.into_reader();
            let mut file = File::create(&new_exe).map_err(|e| format!("Ошибка записи файла: {}", e))?;
            let mut buf = vec![0u8; 64 * 1024];
            let mut downloaded: u64 = 0;

            loop {
                let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    break;
                }
                file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                downloaded += n as u64;
                if let Ok(mut g) = UPDATE_STATE.lock() {
                    g.downloaded = downloaded;
                }
            }
            file.flush().map_err(|e| e.to_string())?;
            drop(file);

            if downloaded < 500_000 {
                let _ = fs::remove_file(&new_exe);
                return Err("Скачанный файл повреждён (слишком маленький размер)".to_string());
            }

            if let Ok(mut g) = UPDATE_STATE.lock() {
                g.status = "applying".to_string();
                g.downloaded = downloaded;
                g.total = downloaded;
            }

            // Write self-replace script that waits for this process to exit, swaps the exe, relaunches, and deletes itself
            let pid = std::process::id();
            let bat_path = env::temp_dir().join(format!("beammng_update_{}.cmd", pid));
            let script = format!(
                "@echo off\r\n\
                chcp 65001 >nul\r\n\
                :wait\r\n\
                tasklist /FI \"PID eq {pid}\" 2>NUL | find /I \"{pid}\" >NUL\r\n\
                if not errorlevel 1 (\r\n\
                  timeout /t 1 /nobreak >nul\r\n\
                  goto wait\r\n\
                )\r\n\
                move /y \"{new_exe}\" \"{cur_exe}\" >nul\r\n\
                start \"\" \"{cur_exe}\"\r\n\
                del \"%~f0\" >nul 2>&1\r\n",
                pid = pid,
                new_exe = new_exe.to_string_lossy(),
                cur_exe = current_exe.to_string_lossy(),
            );
            fs::write(&bat_path, script.as_bytes())
                .map_err(|e| format!("Не удалось создать скрипт обновления: {}", e))?;

            let mut cmd = Command::new("cmd.exe");
            cmd.args(["/c", &bat_path.to_string_lossy()]);
            #[cfg(target_os = "windows")]
            cmd.creation_flags(CREATE_NO_WINDOW);
            cmd.spawn()
                .map_err(|e| format!("Не удалось запустить установщик обновления: {}", e))?;

            if let Ok(mut g) = UPDATE_STATE.lock() {
                g.status = "done".to_string();
            }

            thread::sleep(Duration::from_millis(400));
            if let Some(win) = crate::get_main_window() {
                let _ = win.close();
            } else {
                std::process::exit(0);
            }
            Ok(())
        })();

        if let Err(err) = run {
            if let Ok(mut g) = UPDATE_STATE.lock() {
                g.status = "error".to_string();
                g.error = err;
            }
        }
    });

    Ok(initial)
}
