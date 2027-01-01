use crate::zip_scanner::{self, ConflictReport};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

fn data_dir() -> PathBuf {
    // Store settings in %LOCALAPPDATA%\BeamMNG.Mods so the exe can live anywhere (even read-only folder)
    let base = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("BeamMNG.Mods");
    let _ = fs::create_dir_all(&dir);
    dir
}

fn config_path() -> PathBuf {
    data_dir().join("config.json")
}
fn profiles_path() -> PathBuf {
    data_dir().join("profiles.json")
}
fn meta_path() -> PathBuf {
    data_dir().join("installed_meta.json")
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    #[serde(default)]
    pub user_dir: String,
    #[serde(default)]
    pub game_exe: String,
    #[serde(default)]
    pub beammp_exe: String,
    #[serde(default = "default_launch_mode")]
    pub launch_mode: String,
    #[serde(default)]
    pub launch_args: String,
    #[serde(default = "default_profile_id")]
    pub active_profile: String,
    // UI customization
    #[serde(default = "default_theme_preset")]
    pub theme_preset: String,
    #[serde(default = "default_accent1")]
    pub accent1: String,
    #[serde(default = "default_accent2")]
    pub accent2: String,
    #[serde(default = "default_bg_opacity")]
    pub bg_opacity: u32,
    #[serde(default = "default_true")]
    pub neon_enabled: bool,
    #[serde(default = "default_neon_intensity")]
    pub neon_intensity: u32,
    #[serde(default = "default_neon_width")]
    pub neon_border_width: u32,
    #[serde(default = "default_corner_radius")]
    pub corner_radius: u32,
}

fn default_launch_mode() -> String {
    "steam".to_string()
}
fn default_profile_id() -> String {
    "default".to_string()
}
fn default_theme_preset() -> String {
    "purple-cyber".to_string()
}
fn default_accent1() -> String {
    "#ff6b1a".to_string()
}
fn default_accent2() -> String {
    "#a855f7".to_string()
}
fn default_bg_opacity() -> u32 {
    88
}
fn default_true() -> bool {
    true
}
fn default_neon_intensity() -> u32 {
    70
}
fn default_neon_width() -> u32 {
    2
}
fn default_corner_radius() -> u32 {
    16
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PathsInfo {
    pub configured: bool,
    pub user_dir: String,
    pub mods_dir: String,
    pub disabled_dir: String,
    pub temp_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ModMeta {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub source_url: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub resource_id: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledMod {
    pub filename: String,
    pub full_path: String,
    pub size: u64,
    pub enabled: bool,
    pub title: String,
    pub version: String,
    pub author: String,
    pub source_url: String,
    pub icon: String,
    pub resource_id: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledResponse {
    pub configured: bool,
    pub mods_dir: String,
    pub mods: Vec<InstalledMod>,
    pub total_size: u64,
    pub enabled_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub mods: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfilesResponse {
    pub active_profile: String,
    pub profiles: Vec<Profile>,
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

fn write_json<T: Serialize>(path: &Path, value: &T) {
    if let Ok(json) = serde_json::to_string_pretty(value) {
        let _ = fs::write(path, json);
    }
}

pub fn normalize_user_dir(raw: &str) -> String {
    let trimmed = raw.trim().trim_end_matches(&['\\', '/'][..]);
    if trimmed.is_empty() {
        return String::new();
    }
    let p = Path::new(trimmed);
    // If user accidentally picked the "mods" folder itself, step up one level so we never write to mods\mods
    if p.file_name()
        .map(|n| n.to_string_lossy().eq_ignore_ascii_case("mods"))
        .unwrap_or(false)
    {
        if let Some(parent) = p.parent() {
            return parent.to_string_lossy().to_string();
        }
    }
    trimmed.to_string()
}

fn read_user_path_from_startup_ini(game_dir: &Path) -> Option<String> {
    let ini = game_dir.join("startup.ini");
    let content = fs::read_to_string(ini).ok()?;
    for line in content.lines() {
        let t = line.trim();
        if t.starts_with(';') || t.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            if k.trim().eq_ignore_ascii_case("UserPath") {
                let val = v.trim().trim_matches('"');
                if !val.is_empty() {
                    let p = PathBuf::from(val);
                    let resolved = if p.is_absolute() { p } else { game_dir.join(p) };
                    if resolved.exists() {
                        return Some(resolved.to_string_lossy().to_string());
                    }
                }
            }
        }
    }
    None
}

fn detect_user_dir_from_exe(exe_path: &str) -> Option<String> {
    if exe_path.is_empty() {
        return None;
    }
    let mut dir = Path::new(exe_path).parent()?;
    // Handle Bin64\BeamNG.drive.x64.exe -> step up to game root
    if dir
        .file_name()
        .map(|n| {
            let s = n.to_string_lossy().to_lowercase();
            s == "bin64" || s == "bin32"
        })
        .unwrap_or(false)
    {
        if let Some(parent) = dir.parent() {
            dir = parent;
        }
    }
    if let Some(from_ini) = read_user_path_from_startup_ini(dir) {
        return Some(from_ini);
    }
    for sub in ["userfolder", "user", "UserData"] {
        let candidate = dir.join(sub);
        if candidate.join("mods").exists() || candidate.exists() {
            if candidate.join("mods").exists() {
                return Some(candidate.to_string_lossy().to_string());
            }
        }
    }
    if dir.join("mods").exists() {
        return Some(dir.to_string_lossy().to_string());
    }
    None
}

fn find_user_dir_inside(base: &Path) -> Option<String> {
    if !base.exists() {
        return None;
    }
    // Modern BeamNG (0.35+) uses "current" inside BeamNG.drive
    let current = base.join("current");
    if current.exists() && (current.join("mods").exists() || current.join("settings").exists()) {
        return Some(current.to_string_lossy().to_string());
    }
    if let Ok(entries) = fs::read_dir(base) {
        let mut versions: Vec<String> = entries
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
            .map(|e| e.file_name().to_string_lossy().to_string())
            .filter(|n| n.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) && n.contains('.'))
            .collect();
        // Sort numerically (0.38 > 0.35 > 0.9)
        versions.sort_by(|a, b| {
            let pa: Vec<u32> = a.split('.').filter_map(|s| s.parse().ok()).collect();
            let pb: Vec<u32> = b.split('.').filter_map(|s| s.parse().ok()).collect();
            pb.cmp(&pa).then_with(|| b.cmp(a))
        });
        for v in versions {
            let cand = base.join(&v);
            if cand.join("mods").exists() || cand.join("settings").exists() {
                return Some(cand.to_string_lossy().to_string());
            }
        }
    }
    if current.exists() {
        return Some(current.to_string_lossy().to_string());
    }
    if base.join("mods").exists() {
        return Some(base.to_string_lossy().to_string());
    }
    None
}

pub fn detect_beamng_user_dir() -> String {
    // 1. Check standard BeamNG userfolders in AppData (covers Steam & non-Steam!)
    let mut bases = Vec::new();
    if let Some(local) = dirs::data_local_dir() {
        // BeamNG 0.35+: %LOCALAPPDATA%\BeamNG\BeamNG.drive\current
        bases.push(local.join("BeamNG").join("BeamNG.drive"));
        // Classic: %LOCALAPPDATA%\BeamNG.drive\0.3x or \current
        bases.push(local.join("BeamNG.drive"));
    }
    if let Some(roaming) = dirs::config_dir() {
        bases.push(roaming.join("BeamNG").join("BeamNG.drive"));
        bases.push(roaming.join("BeamNG.drive"));
    }
    if let Some(docs) = dirs::document_dir() {
        bases.push(docs.join("BeamNG.drive"));
        bases.push(docs.join("BeamNG").join("BeamNG.drive"));
    }
    if let Some(home) = dirs::home_dir() {
        bases.push(home.join("BeamNG.drive"));
    }

    for base in &bases {
        if let Some(found) = find_user_dir_inside(base) {
            return normalize_user_dir(&found);
        }
    }

    // 2. Check next to detected game exe (portable / standalone / custom startup.ini)
    let exe = detect_beamng_exe();
    if let Some(from_exe) = detect_user_dir_from_exe(&exe) {
        return normalize_user_dir(&from_exe);
    }

    String::new()
}

fn steam_library_paths() -> Vec<PathBuf> {
    let mut libs = Vec::new();
    let vdf_candidates = [
        r"C:\Program Files (x86)\Steam\steamapps\libraryfolders.vdf",
        r"C:\Program Files\Steam\steamapps\libraryfolders.vdf",
        r"D:\Steam\steamapps\libraryfolders.vdf",
        r"E:\Steam\steamapps\libraryfolders.vdf",
    ];
    for vdf in vdf_candidates {
        let p = Path::new(vdf);
        if !p.exists() {
            continue;
        }
        if let Ok(content) = fs::read_to_string(p) {
            for line in content.lines() {
                let t = line.trim();
                if t.starts_with("\"path\"") {
                    if let Some(rest) = t.strip_prefix("\"path\"") {
                        let val = rest.trim().trim_matches('"').replace("\\\\", "\\");
                        if !val.is_empty() {
                            libs.push(PathBuf::from(val));
                        }
                    }
                }
            }
        }
    }
    libs
}

pub fn detect_beamng_exe() -> String {
    // 1. Dynamic Steam library folders from libraryfolders.vdf
    for lib in steam_library_paths() {
        for rel in [
            r"steamapps\common\BeamNG.drive\BeamNG.drive.exe",
            r"steamapps\common\BeamNG.drive\Bin64\BeamNG.drive.x64.exe",
        ] {
            let p = lib.join(rel);
            if p.exists() {
                return p.to_string_lossy().to_string();
            }
        }
    }

    // 2. Common Steam & non-Steam/standalone locations across drives C..G
    for drive in ['C', 'D', 'E', 'F', 'G'] {
        for rel in [
            r"Program Files (x86)\Steam\steamapps\common\BeamNG.drive\BeamNG.drive.exe",
            r"Program Files\Steam\steamapps\common\BeamNG.drive\BeamNG.drive.exe",
            r"SteamLibrary\steamapps\common\BeamNG.drive\BeamNG.drive.exe",
            r"Games\BeamNG.drive\BeamNG.drive.exe",
            r"Games\BeamNG.drive\Bin64\BeamNG.drive.x64.exe",
            r"Games\BeamNG drive\BeamNG.drive.exe",
            r"BeamNG.drive\BeamNG.drive.exe",
            r"BeamNG.drive\Bin64\BeamNG.drive.x64.exe",
            r"BeamNG\BeamNG.drive.exe",
        ] {
            let p = PathBuf::from(format!(r"{}:\{}", drive, rel));
            if p.exists() {
                return p.to_string_lossy().to_string();
            }
        }
    }
    String::new()
}

pub fn detect_beammp_exe() -> String {
    if let Some(local) = dirs::data_local_dir() {
        let p = local.join("BeamMP-Launcher").join("BeamMP-Launcher.exe");
        if p.exists() {
            return p.to_string_lossy().to_string();
        }
    }
    if let Some(roaming) = dirs::config_dir() {
        let p = roaming.join("BeamMP-Launcher").join("BeamMP-Launcher.exe");
        if p.exists() {
            return p.to_string_lossy().to_string();
        }
    }
    String::new()
}

pub fn get_config() -> Config {
    let mut cfg: Config = read_json(&config_path()).unwrap_or_default();
    if cfg.user_dir.is_empty() {
        cfg.user_dir = detect_beamng_user_dir();
    }
    if cfg.game_exe.is_empty() {
        cfg.game_exe = detect_beamng_exe();
    }
    if cfg.beammp_exe.is_empty() {
        cfg.beammp_exe = detect_beammp_exe();
    }
    if cfg.launch_mode.is_empty() {
        cfg.launch_mode = default_launch_mode();
    }
    if cfg.active_profile.is_empty() {
        cfg.active_profile = default_profile_id();
    }
    if cfg.theme_preset.is_empty() {
        cfg.theme_preset = default_theme_preset();
    }
    if cfg.accent1.is_empty() {
        cfg.accent1 = default_accent1();
    }
    if cfg.accent2.is_empty() {
        cfg.accent2 = default_accent2();
    }
    if cfg.bg_opacity == 0 {
        cfg.bg_opacity = default_bg_opacity();
    }
    if cfg.neon_border_width == 0 {
        cfg.neon_border_width = default_neon_width();
    }
    cfg
}

pub fn save_config_patch(patch: serde_json::Value) -> Config {
    let mut cfg = get_config();
    if let Some(v) = patch.get("userDir").and_then(|x| x.as_str()) {
        cfg.user_dir = normalize_user_dir(v);
    }
    if let Some(v) = patch.get("gameExe").and_then(|x| x.as_str()) {
        cfg.game_exe = v.trim().to_string();
    }
    if let Some(v) = patch.get("beammpExe").and_then(|x| x.as_str()) {
        cfg.beammp_exe = v.trim().to_string();
    }
    if let Some(v) = patch.get("launchMode").and_then(|x| x.as_str()) {
        cfg.launch_mode = v.trim().to_string();
    }
    if let Some(v) = patch.get("launchArgs").and_then(|x| x.as_str()) {
        cfg.launch_args = v.trim().to_string();
    }
    if let Some(v) = patch.get("activeProfile").and_then(|x| x.as_str()) {
        cfg.active_profile = v.trim().to_string();
    }
    if let Some(v) = patch.get("themePreset").and_then(|x| x.as_str()) {
        cfg.theme_preset = v.trim().to_string();
    }
    if let Some(v) = patch.get("accent1").and_then(|x| x.as_str()) {
        cfg.accent1 = v.trim().to_string();
    }
    if let Some(v) = patch.get("accent2").and_then(|x| x.as_str()) {
        cfg.accent2 = v.trim().to_string();
    }
    if let Some(v) = patch.get("bgOpacity").and_then(|x| x.as_u64()) {
        cfg.bg_opacity = (v as u32).clamp(40, 100);
    }
    if let Some(v) = patch.get("neonEnabled").and_then(|x| x.as_bool()) {
        cfg.neon_enabled = v;
    }
    if let Some(v) = patch.get("neonIntensity").and_then(|x| x.as_u64()) {
        cfg.neon_intensity = (v as u32).clamp(0, 100);
    }
    if let Some(v) = patch.get("neonBorderWidth").and_then(|x| x.as_u64()) {
        cfg.neon_border_width = (v as u32).clamp(1, 4);
    }
    if let Some(v) = patch.get("cornerRadius").and_then(|x| x.as_u64()) {
        cfg.corner_radius = (v as u32).clamp(0, 26);
    }
    write_json(&config_path(), &cfg);
    cfg
}

pub fn pick_folder(title: &str) -> Option<String> {
    rfd::FileDialog::new()
        .set_title(title)
        .pick_folder()
        .map(|p| p.to_string_lossy().to_string())
}

pub fn pick_exe(title: &str) -> Option<String> {
    rfd::FileDialog::new()
        .set_title(title)
        .add_filter("Executable", &["exe"])
        .pick_file()
        .map(|p| p.to_string_lossy().to_string())
}

pub fn get_paths() -> PathsInfo {
    let cfg = get_config();
    if cfg.user_dir.is_empty() {
        return PathsInfo {
            configured: false,
            user_dir: String::new(),
            mods_dir: String::new(),
            disabled_dir: String::new(),
            temp_dir: String::new(),
        };
    }
    let user = PathBuf::from(&cfg.user_dir);
    PathsInfo {
        configured: true,
        user_dir: cfg.user_dir,
        mods_dir: user.join("mods").to_string_lossy().to_string(),
        disabled_dir: user.join("mods_disabled").to_string_lossy().to_string(),
        temp_dir: user.join("temp").to_string_lossy().to_string(),
    }
}

fn get_meta() -> HashMap<String, ModMeta> {
    read_json(&meta_path()).unwrap_or_default()
}

pub fn register_installed_mod(filename: &str, info: ModMeta) {
    let mut meta = get_meta();
    meta.insert(filename.to_string(), info);
    write_json(&meta_path(), &meta);

    let cfg = get_config();
    let mut profiles = get_profiles_raw();
    if let Some(active) = profiles.iter_mut().find(|p| p.id == cfg.active_profile) {
        if !active.mods.iter().any(|m| m == filename) {
            active.mods.push(filename.to_string());
            active.mods.sort();
            write_json(&profiles_path(), &profiles);
        }
    }
}

fn ensure_safe_filename(filename: &str) -> Result<String, String> {
    let base = Path::new(filename)
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    if base.is_empty() || base != filename || !base.to_lowercase().ends_with(".zip") {
        return Err("Некорректное имя файла мода".to_string());
    }
    Ok(base)
}

pub fn list_installed_mods() -> InstalledResponse {
    let paths = get_paths();
    if !paths.configured {
        return InstalledResponse {
            configured: false,
            mods_dir: String::new(),
            mods: Vec::new(),
            total_size: 0,
            enabled_count: 0,
        };
    }

    let meta = get_meta();
    let mut mods = Vec::new();

    let mut scan_dir = |dir: &str, enabled: bool| {
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if !p.is_file() {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().to_string();
                if !name.to_lowercase().ends_with(".zip") {
                    continue;
                }
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                let m = meta.get(&name);
                let default_title = name.strip_suffix(".zip").or_else(|| name.strip_suffix(".ZIP")).unwrap_or(&name).to_string();
                mods.push(InstalledMod {
                    title: m.map(|x| x.title.clone()).filter(|s| !s.is_empty()).unwrap_or(default_title),
                    version: m.map(|x| x.version.clone()).unwrap_or_default(),
                    author: m.map(|x| x.author.clone()).unwrap_or_default(),
                    source_url: m.map(|x| x.source_url.clone()).unwrap_or_default(),
                    icon: m.map(|x| x.icon.clone()).unwrap_or_default(),
                    resource_id: m.map(|x| x.resource_id.clone()).unwrap_or_default(),
                    filename: name,
                    full_path: p.to_string_lossy().to_string(),
                    size,
                    enabled,
                });
            }
        }
    };

    scan_dir(&paths.mods_dir, true);
    let repo_dir = PathBuf::from(&paths.mods_dir).join("repo");
    if repo_dir.exists() {
        scan_dir(&repo_dir.to_string_lossy(), true);
    }
    scan_dir(&paths.disabled_dir, false);

    mods.sort_by(|a, b| b.enabled.cmp(&a.enabled).then_with(|| a.title.cmp(&b.title)));
    let total_size = mods.iter().map(|m| m.size).sum();
    let enabled_count = mods.iter().filter(|m| m.enabled).count();

    InstalledResponse {
        configured: true,
        mods_dir: paths.mods_dir,
        mods,
        total_size,
        enabled_count,
    }
}

pub fn toggle_mod(filename: &str, enabled: bool) -> Result<serde_json::Value, String> {
    let safe = ensure_safe_filename(filename)?;
    let paths = get_paths();
    if !paths.configured {
        return Err("Не указана папка BeamNG.drive".to_string());
    }
    fs::create_dir_all(&paths.mods_dir).map_err(|e| e.to_string())?;
    fs::create_dir_all(&paths.disabled_dir).map_err(|e| e.to_string())?;

    let from = if enabled {
        PathBuf::from(&paths.disabled_dir).join(&safe)
    } else {
        let p_main = PathBuf::from(&paths.mods_dir).join(&safe);
        let p_repo = PathBuf::from(&paths.mods_dir).join("repo").join(&safe);
        if p_main.exists() { p_main } else { p_repo }
    };
    let to = PathBuf::from(if enabled { &paths.mods_dir } else { &paths.disabled_dir }).join(&safe);

    if to.exists() && !from.exists() {
        return Ok(serde_json::json!({ "filename": safe, "enabled": enabled }));
    }
    if !from.exists() {
        return Err(format!("Файл не найден: {}", safe));
    }
    fs::rename(&from, &to).map_err(|e| e.to_string())?;

    let cfg = get_config();
    let mut profiles = get_profiles_raw();
    if let Some(active) = profiles.iter_mut().find(|p| p.id == cfg.active_profile) {
        let mut set: HashSet<String> = active.mods.iter().cloned().collect();
        if enabled {
            set.insert(safe.clone());
        } else {
            set.remove(&safe);
        }
        let mut list: Vec<String> = set.into_iter().collect();
        list.sort();
        active.mods = list;
        write_json(&profiles_path(), &profiles);
    }

    Ok(serde_json::json!({ "filename": safe, "enabled": enabled }))
}

pub fn delete_mod(filename: &str) -> Result<serde_json::Value, String> {
    let safe = ensure_safe_filename(filename)?;
    let paths = get_paths();
    if !paths.configured {
        return Err("Не указана папка BeamNG.drive".to_string());
    }
    let p1 = PathBuf::from(&paths.mods_dir).join(&safe);
    let p2 = PathBuf::from(&paths.mods_dir).join("repo").join(&safe);
    let p3 = PathBuf::from(&paths.disabled_dir).join(&safe);
    let mut removed = false;
    for p in [p1, p2, p3] {
        if p.exists() {
            fs::remove_file(&p).map_err(|e| e.to_string())?;
            removed = true;
        }
    }
    if !removed {
        return Err(format!("Файл не найден: {}", safe));
    }

    let mut meta = get_meta();
    meta.remove(&safe);
    write_json(&meta_path(), &meta);

    let mut profiles = get_profiles_raw();
    for p in &mut profiles {
        p.mods.retain(|m| m != &safe);
    }
    write_json(&profiles_path(), &profiles);

    Ok(serde_json::json!({ "filename": safe, "deleted": true }))
}

fn get_profiles_raw() -> Vec<Profile> {
    if let Some(list) = read_json::<Vec<Profile>>(&profiles_path()) {
        if !list.is_empty() {
            return list;
        }
    }
    let enabled: Vec<String> = list_installed_mods()
        .mods
        .into_iter()
        .filter(|m| m.enabled)
        .map(|m| m.filename)
        .collect();
    let initial = vec![Profile {
        id: "default".to_string(),
        name: "Основной".to_string(),
        mods: enabled,
    }];
    write_json(&profiles_path(), &initial);
    initial
}

pub fn list_profiles() -> ProfilesResponse {
    let cfg = get_config();
    ProfilesResponse {
        active_profile: cfg.active_profile,
        profiles: get_profiles_raw(),
    }
}

pub fn create_profile(name: &str, copy_current: bool) -> Result<Profile, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("Укажите название профиля".to_string());
    }
    let mut profiles = get_profiles_raw();
    let mods = if copy_current {
        list_installed_mods()
            .mods
            .into_iter()
            .filter(|m| m.enabled)
            .map(|m| m.filename)
            .collect()
    } else {
        Vec::new()
    };
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let profile = Profile {
        id: format!("p_{}", ts),
        name: trimmed.to_string(),
        mods,
    };
    profiles.push(profile.clone());
    write_json(&profiles_path(), &profiles);
    Ok(profile)
}

pub fn activate_profile(id: &str) -> Result<serde_json::Value, String> {
    let profiles = get_profiles_raw();
    let target = profiles
        .iter()
        .find(|p| p.id == id)
        .ok_or_else(|| "Профиль не найден".to_string())?;
    let paths = get_paths();
    let mut moved = 0usize;

    if paths.configured {
        fs::create_dir_all(&paths.mods_dir).map_err(|e| e.to_string())?;
        fs::create_dir_all(&paths.disabled_dir).map_err(|e| e.to_string())?;
        let desired: HashSet<&String> = target.mods.iter().collect();
        for m in list_installed_mods().mods {
            let should_enable = desired.contains(&m.filename);
            if should_enable && !m.enabled {
                let _ = fs::rename(
                    PathBuf::from(&paths.disabled_dir).join(&m.filename),
                    PathBuf::from(&paths.mods_dir).join(&m.filename),
                );
                moved += 1;
            } else if !should_enable && m.enabled {
                let _ = fs::rename(
                    PathBuf::from(&paths.mods_dir).join(&m.filename),
                    PathBuf::from(&paths.disabled_dir).join(&m.filename),
                );
                moved += 1;
            }
        }
    }

    save_config_patch(serde_json::json!({ "activeProfile": id }));
    Ok(serde_json::json!({ "activeProfile": id, "moved": moved }))
}

pub fn delete_profile(id: &str) -> Result<serde_json::Value, String> {
    if id == "default" {
        return Err("Нельзя удалить основной профиль".to_string());
    }
    let mut profiles = get_profiles_raw();
    let before = profiles.len();
    profiles.retain(|p| p.id != id);
    if profiles.len() == before {
        return Err("Профиль не найден".to_string());
    }
    write_json(&profiles_path(), &profiles);
    if get_config().active_profile == id {
        let _ = activate_profile("default");
    }
    Ok(serde_json::json!({ "deleted": id }))
}

pub fn check_conflicts() -> ConflictReport {
    let installed = list_installed_mods();
    if !installed.configured {
        return ConflictReport {
            configured: false,
            scanned_mods: 0,
            total_conflicts: 0,
            pairs: Vec::new(),
            conflicts: Vec::new(),
            errors: Vec::new(),
        };
    }
    let enabled: Vec<(String, PathBuf)> = installed
        .mods
        .into_iter()
        .filter(|m| m.enabled)
        .map(|m| (m.filename, PathBuf::from(m.full_path)))
        .collect();
    zip_scanner::scan_conflicts(&enabled)
}

fn dir_size(path: &Path) -> u64 {
    let mut total = 0u64;
    if let Ok(entries) = fs::read_dir(path) {
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                total += dir_size(&p);
            } else {
                total += e.metadata().map(|m| m.len()).unwrap_or(0);
            }
        }
    }
    total
}

pub fn clear_cache() -> Result<serde_json::Value, String> {
    let paths = get_paths();
    if !paths.configured {
        return Err("Не указана папка BeamNG.drive".to_string());
    }
    let temp = PathBuf::from(&paths.temp_dir);
    if !temp.exists() {
        return Ok(serde_json::json!({ "cleared": true, "freedBytes": 0 }));
    }
    let freed = dir_size(&temp);
    fs::remove_dir_all(&temp).map_err(|e| e.to_string())?;
    Ok(serde_json::json!({ "cleared": true, "freedBytes": freed }))
}

pub fn open_folder(target: &str) -> Result<serde_json::Value, String> {
    let paths = get_paths();
    let dir = match target {
        "disabled" => paths.disabled_dir,
        "user" => paths.user_dir,
        "config" => data_dir().to_string_lossy().to_string(),
        _ => paths.mods_dir,
    };
    if dir.is_empty() {
        return Err("Папка не настроена".to_string());
    }
    let _ = fs::create_dir_all(&dir);
    let _ = Command::new("explorer.exe").arg(&dir).spawn();
    Ok(serde_json::json!({ "opened": dir }))
}

pub fn open_github() {
    let mut cmd = Command::new("cmd.exe");
    cmd.args(["/c", "start", "", "https://github.com/Koemiro/BeamMNG.mods"]);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let _ = cmd.spawn();
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModUpdateItem {
    pub filename: String,
    pub title: String,
    pub slug: String,
    pub current_version: String,
    pub latest_version: String,
    pub file_size: String,
    pub has_update: bool,
}

pub fn check_installed_mod_updates() -> serde_json::Value {
    let installed = list_installed_mods();
    let mut updates: Vec<ModUpdateItem> = Vec::new();
    let mut checked = 0usize;
    let mut skipped = 0usize;
    let mut errors = 0usize;

    for m in installed.mods {
        if m.source_url.is_empty() || !m.source_url.contains("beamng.com/resources/") {
            skipped += 1;
            continue;
        }
        let slug = match m.source_url.find("resources/") {
            Some(pos) => m.source_url[pos..].to_string(),
            None => {
                skipped += 1;
                continue;
            }
        };
        checked += 1;
        match crate::beamng::get_resource_detail(&slug) {
            Ok(detail) => {
                let cur = m.version.trim().to_string();
                let lat = detail.version.trim().to_string();
                let has_update = !lat.is_empty() && lat != cur;
                if has_update {
                    updates.push(ModUpdateItem {
                        filename: m.filename,
                        title: m.title,
                        slug: detail.slug,
                        current_version: cur,
                        latest_version: lat,
                        file_size: detail.file_size,
                        has_update: true,
                    });
                }
            }
            Err(_) => {
                errors += 1;
            }
        }
    }

    serde_json::json!({
        "checked": checked,
        "skipped": skipped,
        "errors": errors,
        "updates": updates,
    })
}

pub fn launch_game(mode: Option<&str>) -> Result<serde_json::Value, String> {
    let cfg = get_config();
    let extra_args: Vec<&str> = cfg
        .launch_args
        .split_whitespace()
        .filter(|s| !s.is_empty())
        .collect();

    if mode == Some("beammp") {
        let exe = if cfg.beammp_exe.is_empty() {
            detect_beammp_exe()
        } else {
            cfg.beammp_exe
        };
        if exe.is_empty() || !Path::new(&exe).exists() {
            return Err("BeamMP-Launcher.exe не найден. Укажите путь в настройках.".to_string());
        }
        let mut cmd = Command::new(&exe);
        if let Some(parent) = Path::new(&exe).parent() {
            cmd.current_dir(parent);
        }
        cmd.spawn().map_err(|e| e.to_string())?;
        return Ok(serde_json::json!({ "launched": "beammp", "target": exe }));
    }

    let launch_mode = mode.unwrap_or(&cfg.launch_mode);
    if launch_mode == "exe" {
        if cfg.game_exe.is_empty() || !Path::new(&cfg.game_exe).exists() {
            return Err("Укажите путь к BeamNG.drive.exe (или BeamNG.drive.x64.exe) в настройках.".to_string());
        }
        let mut cmd = Command::new(&cfg.game_exe);
        if !extra_args.is_empty() {
            cmd.args(&extra_args);
        }
        if let Some(parent) = Path::new(&cfg.game_exe).parent() {
            cmd.current_dir(parent);
        }
        cmd.spawn().map_err(|e| e.to_string())?;
        return Ok(serde_json::json!({ "launched": "exe", "target": cfg.game_exe }));
    }

    let mut cmd = Command::new("cmd.exe");
    cmd.args(["/c", "start", "", "steam://rungameid/284160"]);
    #[cfg(target_os = "windows")]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.spawn().map_err(|e| e.to_string())?;
    Ok(serde_json::json!({ "launched": "steam", "target": "steam://rungameid/284160" }))
}
