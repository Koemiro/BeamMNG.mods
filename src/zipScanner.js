'use strict';

const fs = require('fs');
const path = require('path');

/**
 * Reads file entries directly from a ZIP file's Central Directory without
 * extracting anything or relying on external binaries.
 * Supports standard ZIP and ZIP64 EOCD fallback (skips ZIP64 if huge).
 */
function listZipEntries(zipPath) {
  const fd = fs.openSync(zipPath, 'r');
  try {
    const stat = fs.fstatSync(fd);
    const fileSize = stat.size;
    if (fileSize < 22) return [];

    // End of Central Directory (EOCD) is in the last 65557 bytes
    const tailLen = Math.min(fileSize, 65557);
    const tailBuf = Buffer.alloc(tailLen);
    fs.readSync(fd, tailBuf, 0, tailLen, fileSize - tailLen);

    let eocdOffset = -1;
    for (let i = tailLen - 22; i >= 0; i--) {
      if (tailBuf.readUInt32LE(i) === 0x06054b50) {
        eocdOffset = i;
        break;
      }
    }
    if (eocdOffset === -1) return [];

    const totalEntries = tailBuf.readUInt16LE(eocdOffset + 10);
    const cdSize = tailBuf.readUInt32LE(eocdOffset + 12);
    const cdOffset = tailBuf.readUInt32LE(eocdOffset + 16);

    if (cdOffset === 0xffffffff || cdSize === 0xffffffff || cdOffset + cdSize > fileSize) {
      return [];
    }

    const cdBuf = Buffer.alloc(cdSize);
    fs.readSync(fd, cdBuf, 0, cdSize, cdOffset);

    const entries = [];
    let pos = 0;
    for (let i = 0; i < totalEntries && pos + 46 <= cdSize; i++) {
      const sig = cdBuf.readUInt32LE(pos);
      if (sig !== 0x02014b50) break;

      const fileNameLen = cdBuf.readUInt16LE(pos + 28);
      const extraLen = cdBuf.readUInt16LE(pos + 30);
      const commentLen = cdBuf.readUInt16LE(pos + 32);

      const nameStart = pos + 46;
      const nameEnd = nameStart + fileNameLen;
      if (nameEnd > cdSize) break;

      const name = cdBuf.toString('utf8', nameStart, nameEnd).replace(/\\/g, '/');
      if (name && !name.endsWith('/')) {
        entries.push(name);
      }

      pos = nameEnd + extraLen + commentLen;
    }

    return entries;
  } finally {
    fs.closeSync(fd);
  }
}

// Files that naturally exist in many mods and are harmless metadata collisions
const IGNORED_FILES = new Set([
  'mod_info.json',
  'info.json',
  'readme.txt',
  'readme.md',
  'license.txt',
  'license',
  'credits.txt',
  'thumbs.db',
  'desktop.ini',
  '.ds_store',
]);

function isIgnoredEntry(entryPath) {
  const lower = entryPath.toLowerCase();
  const base = path.posix.basename(lower);
  if (IGNORED_FILES.has(base)) return true;
  if (lower.startsWith('mod_info/')) return true;
  if (lower.startsWith('__macosx/')) return true;
  return false;
}

/**
 * Scans an array of { filename, fullPath } mod zips and returns conflicting paths.
 */
function scanConflicts(mods) {
  const pathMap = new Map();
  const errors = [];

  for (const mod of mods) {
    let entries;
    try {
      entries = listZipEntries(mod.fullPath);
    } catch (err) {
      errors.push({ filename: mod.filename, error: err.message });
      continue;
    }

    for (const entry of entries) {
      if (isIgnoredEntry(entry)) continue;
      const key = entry.toLowerCase();
      let list = pathMap.get(key);
      if (!list) {
        list = { path: entry, mods: [] };
        pathMap.set(key, list);
      }
      if (!list.mods.includes(mod.filename)) {
        list.mods.push(mod.filename);
      }
    }
  }

  const conflicts = [];
  const pairCounts = new Map();

  for (const item of pathMap.values()) {
    if (item.mods.length > 1) {
      conflicts.push(item);
      const sorted = [...item.mods].sort();
      for (let i = 0; i < sorted.length; i++) {
        for (let j = i + 1; j < sorted.length; j++) {
          const pk = `${sorted[i]}|||${sorted[j]}`;
          pairCounts.set(pk, (pairCounts.get(pk) || 0) + 1);
        }
      }
    }
  }

  conflicts.sort((a, b) => b.mods.length - a.mods.length || a.path.localeCompare(b.path));

  const pairs = [...pairCounts.entries()]
    .map(([key, count]) => {
      const [modA, modB] = key.split('|||');
      return { modA, modB, count };
    })
    .sort((a, b) => b.count - a.count);

  return {
    scannedMods: mods.length,
    totalConflicts: conflicts.length,
    pairs,
    conflicts: conflicts.slice(0, 500),
    errors,
  };
}

module.exports = { listZipEntries, scanConflicts };
