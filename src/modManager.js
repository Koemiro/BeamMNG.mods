'use strict';

const fs = require('fs');
const path = require('path');
const { spawn } = require('child_process');
const { scanConflicts } = require('./zipScanner');

const DATA_DIR = path.join(__dirname, '..', 'data');
const CONFIG_PATH = path.join(DATA_DIR, 'config.json');
const PROFILES_PATH = path.join(DATA_DIR, 'profiles.json');
const META_PATH = path.join(DATA_DIR, 'installed_meta.json');

function ensureDataDir() {
  fs.mkdirSync(DATA_DIR, { recursive: true });
}

function readJson(filePath, fallback) {
  try {
    if (!fs.existsSync(filePath)) return fallback;
    return JSON.parse(fs.readFileSync(filePath, 'utf8'));
  } catch {
    return fallback;
  }
}

function writeJson(filePath, data) {
  ensureDataDir();
  fs.writeFileSync(filePath, JSON.stringify(data, null, 2), 'utf8');
}

function detectBeamNGUserDir() {
  const localAppData = process.env.LOCALAPPDATA || '';
  const candidates = [
    path.join(localAppData, 'BeamNG.drive'),
    path.join(process.env.USERPROFILE || '', 'Documents', 'BeamNG.drive'),
  ];

  for (const base of candidates) {
    if (!base || !fs.existsSync(base)) continue;
    try {
      const entries = fs.readdirSync(base, { withFileTypes: true });
      // Find highest version directory like 0.34, 0.35, 0.36
      const versions = entries
        .filter(e => e.isDirectory() && /^\d+\.\d+/.test(e.name))
        .map(e => e.name)
        .sort((a, b) => b.localeCompare(a, undefined, { numeric: true }));
      if (versions.length > 0) {
        return path.join(base, versions[0]);
      }
      if (fs.existsSync(path.join(base, 'mods'))) {
        return base;
      }
    } catch {
      // ignore
    }
  }
  return '';
}

function detectBeamNGExe() {
  const candidates = [
    'C:\\Program Files (x86)\\Steam\\steamapps\\common\\BeamNG.drive\\BeamNG.drive.exe',
    'C:\\Program Files\\Steam\\steamapps\\common\\BeamNG.drive\\BeamNG.drive.exe',
    'D:\\SteamLibrary\\steamapps\\common\\BeamNG.drive\\BeamNG.drive.exe',
    'E:\\SteamLibrary\\steamapps\\common\\BeamNG.drive\\BeamNG.drive.exe',
    'F:\\SteamLibrary\\steamapps\\common\\BeamNG.drive\\BeamNG.drive.exe',
  ];
  for (const exe of candidates) {
    if (fs.existsSync(exe)) return exe;
  }
  return '';
}

function detectBeamMPExe() {
  const localAppData = process.env.LOCALAPPDATA || '';
  const candidates = [
    path.join(localAppData, 'BeamMP-Launcher', 'BeamMP-Launcher.exe'),
    path.join(process.env.APPDATA || '', 'BeamMP-Launcher', 'BeamMP-Launcher.exe'),
  ];
  for (const exe of candidates) {
    if (exe && fs.existsSync(exe)) return exe;
  }
  return '';
}

function getConfig() {
  const saved = readJson(CONFIG_PATH, {});
  const userDir = saved.userDir || detectBeamNGUserDir();
  const gameExe = saved.gameExe !== undefined ? saved.gameExe : detectBeamNGExe();
  const beammpExe = saved.beammpExe !== undefined ? saved.beammpExe : detectBeamMPExe();
  const launchMode = saved.launchMode || 'steam'; // 'steam' | 'exe'
  const activeProfile = saved.activeProfile || 'default';

  return { userDir, gameExe, beammpExe, launchMode, activeProfile };
}

function saveConfig(patch) {
  const current = getConfig();
  const updated = { ...current, ...patch };
  writeJson(CONFIG_PATH, updated);
  return updated;
}

function getPaths() {
  const cfg = getConfig();
  if (!cfg.userDir) {
    return { configured: false, userDir: '', modsDir: '', disabledDir: '', tempDir: '' };
  }
  const modsDir = path.join(cfg.userDir, 'mods');
  const disabledDir = path.join(cfg.userDir, 'mods_disabled');
  const tempDir = path.join(cfg.userDir, 'temp');
  return { configured: true, userDir: cfg.userDir, modsDir, disabledDir, tempDir };
}

function getMeta() {
  return readJson(META_PATH, {});
}

function setModMeta(filename, info) {
  const meta = getMeta();
  meta[filename] = { ...(meta[filename] || {}), ...info, installedAt: new Date().toISOString() };
  writeJson(META_PATH, meta);
}

function removeModMeta(filename) {
  const meta = getMeta();
  if (meta[filename]) {
    delete meta[filename];
    writeJson(META_PATH, meta);
  }
}

function listInstalledMods() {
  const paths = getPaths();
  if (!paths.configured) {
    return { configured: false, modsDir: '', mods: [], totalSize: 0, enabledCount: 0 };
  }

  const meta = getMeta();
  const mods = [];

  const scanDir = (dir, enabled) => {
    if (!fs.existsSync(dir)) return;
    let entries;
    try {
      entries = fs.readdirSync(dir, { withFileTypes: true });
    } catch {
      return;
    }
    for (const entry of entries) {
      if (!entry.isFile()) continue;
      if (!entry.name.toLowerCase().endsWith('.zip')) continue;
      const fullPath = path.join(dir, entry.name);
      let stat;
      try {
        stat = fs.statSync(fullPath);
      } catch {
        continue;
      }
      const m = meta[entry.name] || {};
      mods.push({
        filename: entry.name,
        fullPath,
        size: stat.size,
        modifiedAt: stat.mtime.toISOString(),
        enabled,
        title: m.title || entry.name.replace(/\.zip$/i, ''),
        version: m.version || '',
        author: m.author || '',
        sourceUrl: m.sourceUrl || '',
        icon: m.icon || '',
        resourceId: m.resourceId || '',
      });
    }
  };

  scanDir(paths.modsDir, true);
  scanDir(paths.disabledDir, false);

  mods.sort((a, b) => Number(b.enabled) - Number(a.enabled) || a.title.localeCompare(b.title));
  const totalSize = mods.reduce((sum, m) => sum + m.size, 0);
  const enabledCount = mods.filter(m => m.enabled).length;

  return {
    configured: true,
    modsDir: paths.modsDir,
    mods,
    totalSize,
    enabledCount,
  };
}

function ensureSafeModName(filename) {
  const base = path.basename(String(filename || ''));
  if (!base || !base.toLowerCase().endsWith('.zip') || base !== filename) {
    throw new Error('Некорректное имя файла мода');
  }
  return base;
}

function toggleMod(filename, enabled) {
  const safe = ensureSafeModName(filename);
  const paths = getPaths();
  if (!paths.configured) throw new Error('Не указана папка BeamNG.drive');

  fs.mkdirSync(paths.modsDir, { recursive: true });
  fs.mkdirSync(paths.disabledDir, { recursive: true });

  const from = path.join(enabled ? paths.disabledDir : paths.modsDir, safe);
  const to = path.join(enabled ? paths.modsDir : paths.disabledDir, safe);

  if (fs.existsSync(to) && !fs.existsSync(from)) {
    return { filename: safe, enabled };
  }
  if (!fs.existsSync(from)) {
    throw new Error(`Файл не найден: ${safe}`);
  }
  fs.renameSync(from, to);

  // Sync active profile list
  const cfg = getConfig();
  const profiles = getProfilesRaw();
  const active = profiles.find(p => p.id === cfg.activeProfile);
  if (active) {
    const set = new Set(active.mods);
    if (enabled) set.add(safe);
    else set.delete(safe);
    active.mods = [...set].sort();
    writeJson(PROFILES_PATH, profiles);
  }

  return { filename: safe, enabled };
}

function deleteMod(filename) {
  const safe = ensureSafeModName(filename);
  const paths = getPaths();
  if (!paths.configured) throw new Error('Не указана папка BeamNG.drive');

  const p1 = path.join(paths.modsDir, safe);
  const p2 = path.join(paths.disabledDir, safe);
  let removed = false;
  if (fs.existsSync(p1)) { fs.unlinkSync(p1); removed = true; }
  if (fs.existsSync(p2)) { fs.unlinkSync(p2); removed = true; }
  if (!removed) throw new Error(`Файл не найден: ${safe}`);

  removeModMeta(safe);

  // Remove from all profiles
  const profiles = getProfilesRaw();
  for (const p of profiles) {
    p.mods = p.mods.filter(m => m !== safe);
  }
  writeJson(PROFILES_PATH, profiles);

  return { filename: safe, deleted: true };
}

// --- Profiles ---

function getProfilesRaw() {
  const saved = readJson(PROFILES_PATH, null);
  if (Array.isArray(saved) && saved.length > 0) return saved;
  const installed = listInstalledMods();
  const enabledNames = installed.mods.filter(m => m.enabled).map(m => m.filename);
  const initial = [{ id: 'default', name: 'Основной', mods: enabledNames }];
  writeJson(PROFILES_PATH, initial);
  return initial;
}

function listProfiles() {
  const cfg = getConfig();
  const profiles = getProfilesRaw();
  return { activeProfile: cfg.activeProfile, profiles };
}

function createProfile(name, copyCurrent = true) {
  const trimmed = String(name || '').trim();
  if (!trimmed) throw new Error('Укажите название профиля');

  const profiles = getProfilesRaw();
  const id = `p_${Date.now()}`;
  const mods = copyCurrent
    ? listInstalledMods().mods.filter(m => m.enabled).map(m => m.filename)
    : [];

  const profile = { id, name: trimmed, mods };
  profiles.push(profile);
  writeJson(PROFILES_PATH, profiles);
  return profile;
}

function deleteProfile(id) {
  if (id === 'default') throw new Error('Нельзя удалить основной профиль');
  let profiles = getProfilesRaw();
  const exists = profiles.some(p => p.id === id);
  if (!exists) throw new Error('Профиль не найден');

  profiles = profiles.filter(p => p.id !== id);
  writeJson(PROFILES_PATH, profiles);

  const cfg = getConfig();
  if (cfg.activeProfile === id) {
    activateProfile('default');
  }
  return { deleted: id };
}

function activateProfile(id) {
  const profiles = getProfilesRaw();
  const target = profiles.find(p => p.id === id);
  if (!target) throw new Error('Профиль не найден');

  const paths = getPaths();
  if (!paths.configured) {
    saveConfig({ activeProfile: id });
    return { activeProfile: id, moved: 0 };
  }

  fs.mkdirSync(paths.modsDir, { recursive: true });
  fs.mkdirSync(paths.disabledDir, { recursive: true });

  const desired = new Set(target.mods);
  const current = listInstalledMods().mods;
  let moved = 0;

  for (const mod of current) {
    const shouldEnable = desired.has(mod.filename);
    if (shouldEnable && !mod.enabled) {
      fs.renameSync(path.join(paths.disabledDir, mod.filename), path.join(paths.modsDir, mod.filename));
      moved++;
    } else if (!shouldEnable && mod.enabled) {
      fs.renameSync(path.join(paths.modsDir, mod.filename), path.join(paths.disabledDir, mod.filename));
      moved++;
    }
  }

  saveConfig({ activeProfile: id });
  return { activeProfile: id, moved };
}

function registerInstalledMod(filename, metaInfo) {
  setModMeta(filename, metaInfo);
  const cfg = getConfig();
  const profiles = getProfilesRaw();
  const active = profiles.find(p => p.id === cfg.activeProfile);
  if (active && !active.mods.includes(filename)) {
    active.mods.push(filename);
    active.mods.sort();
    writeJson(PROFILES_PATH, profiles);
  }
}

// --- Conflicts, Cache, Launch ---

function checkConflicts() {
  const installed = listInstalledMods();
  if (!installed.configured) {
    return { configured: false, scannedMods: 0, totalConflicts: 0, pairs: [], conflicts: [], errors: [] };
  }
  const enabled = installed.mods.filter(m => m.enabled);
  const result = scanConflicts(enabled);
  return { configured: true, ...result };
}

function clearCache() {
  const paths = getPaths();
  if (!paths.configured) throw new Error('Не указана папка BeamNG.drive');
  if (!fs.existsSync(paths.tempDir)) {
    return { cleared: true, freedBytes: 0 };
  }

  const calcSize = dir => {
    let total = 0;
    try {
      for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
        const full = path.join(dir, entry.name);
        if (entry.isDirectory()) total += calcSize(full);
        else {
          try { total += fs.statSync(full).size; } catch { /* ignore */ }
        }
      }
    } catch { /* ignore */ }
    return total;
  };

  const freedBytes = calcSize(paths.tempDir);
  fs.rmSync(paths.tempDir, { recursive: true, force: true });
  return { cleared: true, freedBytes };
}

function openFolder(target) {
  const paths = getPaths();
  const dir = target === 'disabled' ? paths.disabledDir : target === 'user' ? paths.userDir : paths.modsDir;
  if (!dir) throw new Error('Папка не настроена');
  fs.mkdirSync(dir, { recursive: true });
  spawn('explorer.exe', [dir], { detached: true, stdio: 'ignore' }).unref();
  return { opened: dir };
}

function launchGame(mode) {
  const cfg = getConfig();
  if (mode === 'beammp') {
    const exe = cfg.beammpExe || detectBeamMPExe();
    if (!exe || !fs.existsSync(exe)) {
      throw new Error('BeamMP-Launcher.exe не найден. Укажите путь в настройках.');
    }
    spawn(exe, [], { detached: true, stdio: 'ignore', cwd: path.dirname(exe) }).unref();
    return { launched: 'beammp', target: exe };
  }

  const launchMode = mode || cfg.launchMode || 'steam';
  if (launchMode === 'exe' && cfg.gameExe && fs.existsSync(cfg.gameExe)) {
    spawn(cfg.gameExe, [], { detached: true, stdio: 'ignore', cwd: path.dirname(cfg.gameExe) }).unref();
    return { launched: 'exe', target: cfg.gameExe };
  }

  spawn('cmd.exe', ['/c', 'start', '', 'steam://rungameid/284160'], { detached: true, stdio: 'ignore' }).unref();
  return { launched: 'steam', target: 'steam://rungameid/284160' };
}

module.exports = {
  getConfig,
  saveConfig,
  getPaths,
  detectBeamNGUserDir,
  detectBeamNGExe,
  detectBeamMPExe,
  listInstalledMods,
  toggleMod,
  deleteMod,
  registerInstalledMod,
  listProfiles,
  createProfile,
  deleteProfile,
  activateProfile,
  checkConflicts,
  clearCache,
  openFolder,
  launchGame,
};
