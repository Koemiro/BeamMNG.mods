'use strict';

const fs = require('fs');
const path = require('path');
const { pipeline } = require('stream/promises');
const { Readable } = require('stream');

const BASE_URL = 'https://www.beamng.com';
const USER_AGENT = 'BeamMNG.Mods/0.1 (local desktop tool)';

const CATEGORIES = [
  { slug: '', name: 'Все' },
  { slug: 'vehicles.2', name: 'Транспорт' },
  { slug: 'terrains-levels-maps.9', name: 'Карты' },
  { slug: 'scenarios.8', name: 'Сценарии' },
  { slug: 'user-interface-apps.10', name: 'UI-приложения' },
  { slug: 'sounds.13', name: 'Звуки' },
  { slug: 'skins.12', name: 'Скины' },
  { slug: 'mods-of-mods.7', name: 'Моды для модов' },
  { slug: 'license-plates.15', name: 'Номера' },
  { slug: 'automation.16', name: 'Automation' },
  { slug: 'track-builder.17', name: 'Track Builder' },
];

const ORDERS = [
  { key: 'last_update', name: 'Недавно обновлённые' },
  { key: 'download_count', name: 'По скачиваниям' },
  { key: 'rating_weighted', name: 'По рейтингу' },
  { key: 'resource_date', name: 'Сначала новые' },
  { key: 'title', name: 'По названию' },
];

// Simple TTL cache so browsing pages feels instant and doesn't hammer beamng.com
const cache = new Map();
const CACHE_TTL_MS = 5 * 60 * 1000;

function getCache(key) {
  const entry = cache.get(key);
  if (!entry) return null;
  if (Date.now() > entry.expires) {
    cache.delete(key);
    return null;
  }
  return entry.value;
}

function setCache(key, value, ttl = CACHE_TTL_MS) {
  if (cache.size > 120) {
    const oldestKey = cache.keys().next().value;
    cache.delete(oldestKey);
  }
  cache.set(key, { value, expires: Date.now() + ttl });
}

function decodeHtml(str) {
  if (!str) return '';
  return str
    .replace(/&amp;/g, '&')
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&quot;/g, '"')
    .replace(/&#039;/g, "'")
    .replace(/&nbsp;/g, ' ')
    .replace(/&#(\d+);/g, (_, n) => String.fromCharCode(Number(n)))
    .replace(/&#x([0-9a-fA-F]+);/g, (_, h) => String.fromCharCode(parseInt(h, 16)));
}

function stripTags(html) {
  return decodeHtml(String(html || '').replace(/<[^>]+>/g, ' ').replace(/\s+/g, ' ').trim());
}

function absoluteUrl(url) {
  if (!url) return '';
  if (url.startsWith('http://') || url.startsWith('https://')) return url;
  return `${BASE_URL}/${url.replace(/^\/+/, '')}`;
}

function parseResourceList(html) {
  const items = [];
  const itemRegex = /<li class="resourceListItem[\s\S]*?<\/li>/g;
  let match;

  while ((match = itemRegex.exec(html)) !== null) {
    const block = match[0];
    const idMatch = block.match(/id="resource-(\d+)"/);
    const id = idMatch ? idMatch[1] : null;
    if (!id) continue;

    const h3Match = block.match(/<h3 class="title">([\s\S]*?)<\/h3>/);
    const titleMatch = h3Match
      ? h3Match[1].match(/<a\s+[^>]*href="(resources\/[^/"?]+\.\d+\/)"[^>]*>([\s\S]*?)<\/a>(?:\s*<span class="version">([\s\S]*?)<\/span>)?/)
      : null;
    if (!titleMatch) continue;

    const pathSlug = titleMatch[1];
    const title = stripTags(titleMatch[2]);
    const version = stripTags(titleMatch[3] || '');

    const iconMatch = block.match(/class="resourceIcon"[^>]*><img[^>]+src="([^"]+)"/);
    const icon = iconMatch ? absoluteUrl(iconMatch[1]) : '';

    const authorMatch = block.match(/href="resources\/authors\/[^"]+"[^>]*>([\s\S]*?)<\/a>/);
    const author = authorMatch ? stripTags(authorMatch[1]) : '';

    const catMatch = block.match(/href="resources\/categories\/[^"]+"[^>]*>([\s\S]*?)<\/a>/);
    const category = catMatch ? stripTags(catMatch[1]) : '';

    const tagMatch = block.match(/<div class="tagLine">([\s\S]*?)<\/div>/);
    const tagline = tagMatch ? stripTags(tagMatch[1]) : '';

    const ratingMatch = block.match(/class="ratings"[^>]+title="([^"]+)"/);
    const rating = ratingMatch ? parseFloat(ratingMatch[1]) : 0;

    const ratingCountMatch = block.match(/<span class="Hint">([\s\S]*?)<\/span>/);
    const ratingCount = ratingCountMatch ? stripTags(ratingCountMatch[1]) : '';

    const dlMatch = block.match(/<dt>Downloads:<\/dt>\s*<dd>([^<]+)<\/dd>/i);
    const downloads = dlMatch ? dlMatch[1].trim() : '0';

    const subMatch = block.match(/<dt>Subscriptions:<\/dt>\s*<dd>([^<]+)<\/dd>/i);
    const subscriptions = subMatch ? subMatch[1].trim() : '';

    const updMatch = block.match(/class="resourceUpdated"[\s\S]*?<span class="DateTime"[^>]*>([^<]+)<\/span>/);
    const updated = updMatch ? updMatch[1].trim() : '';

    items.push({
      id,
      slug: pathSlug,
      url: absoluteUrl(pathSlug),
      title,
      version,
      icon,
      author,
      category,
      tagline,
      rating: Number.isFinite(rating) ? rating : 0,
      ratingCount,
      downloads,
      subscriptions,
      updated,
    });
  }

  const lastMatch = html.match(/data-last="(\d+)"/);
  const totalPages = lastMatch ? parseInt(lastMatch[1], 10) : (items.length > 0 ? 1 : 0);

  return { items, totalPages };
}

async function fetchHtml(url) {
  const res = await fetch(url, {
    headers: {
      'User-Agent': USER_AGENT,
      'Accept': 'text/html,application/xhtml+xml',
      'Accept-Language': 'en-US,en;q=0.9',
    },
    redirect: 'follow',
    signal: AbortSignal.timeout(20000),
  });

  if (!res.ok) {
    throw new Error(`HTTP ${res.status} при запросе ${url}`);
  }
  return res.text();
}

async function listResources({ category = '', order = 'last_update', page = 1 } = {}) {
  const safePage = Math.max(1, parseInt(page, 10) || 1);
  const safeOrder = ORDERS.some(o => o.key === order) ? order : 'last_update';
  const safeCat = CATEGORIES.some(c => c.slug === category) ? category : '';

  const url = safeCat
    ? `${BASE_URL}/resources/categories/${safeCat}/?order=${safeOrder}&page=${safePage}`
    : `${BASE_URL}/resources/?order=${safeOrder}&page=${safePage}`;

  const cached = getCache(url);
  if (cached) return cached;

  const html = await fetchHtml(url);
  const parsed = parseResourceList(html);
  const result = {
    page: safePage,
    order: safeOrder,
    category: safeCat,
    totalPages: parsed.totalPages,
    items: parsed.items,
  };
  setCache(url, result);
  return result;
}

/**
 * Searches BeamNG resources by scanning public /resources/ listing pages
 * (avoids /search/search, which is gated by a CrowdSec Challenge).
 */
async function searchResources({ query = '', category = '', order = 'download_count', pagesToScan = 4 } = {}) {
  const q = String(query || '').trim().toLowerCase();
  if (!q) return listResources({ category, order, page: 1 });

  const terms = q.split(/\s+/).filter(Boolean);
  const cacheKey = `search:${category}:${order}:${q}`;
  const cached = getCache(cacheKey);
  if (cached) return cached;

  const seen = new Set();
  const matched = [];
  let scanned = 0;

  for (let p = 1; p <= pagesToScan; p++) {
    const pageData = await listResources({ category, order, page: p });
    scanned++;
    for (const item of pageData.items) {
      if (seen.has(item.id)) continue;
      seen.add(item.id);
      const hay = `${item.title} ${item.author} ${item.category} ${item.tagline}`.toLowerCase();
      if (terms.every(t => hay.includes(t))) {
        matched.push(item);
      }
    }
    if (p >= pageData.totalPages) break;
  }

  const result = {
    page: 1,
    query: query.trim(),
    scannedPages: scanned,
    totalPages: 1,
    items: matched,
    note: `Поиск выполнен по первым ${scanned} стр. категории (/search на beamng.com закрыт CrowdSec).`,
  };
  setCache(cacheKey, result, 3 * 60 * 1000);
  return result;
}

function sanitizeDescriptionHtml(rawHtml) {
  let html = String(rawHtml || '');
  // Drop scripts, styles, iframes, objects
  html = html.replace(/<(script|style|iframe|object|embed)[^>]*>[\s\S]*?<\/\1>/gi, '');
  // Remove inline event handlers
  html = html.replace(/\s+on\w+="[^"]*"/gi, '');
  html = html.replace(/\s+on\w+='[^']*'/gi, '');
  // Rewrite relative src/href to beamng.com
  html = html.replace(/(src|href)="(?!https?:|data:|mailto:|#)([^"]+)"/gi, (_, attr, rel) => {
    return `${attr}="${absoluteUrl(rel)}"`;
  });
  // Make links open in new tab
  html = html.replace(/<a\s+/gi, '<a target="_blank" rel="noopener noreferrer" ');
  return html;
}

async function getResourceDetail(slug) {
  const cleanSlug = String(slug || '').replace(/^\/+/, '').replace(/^https?:\/\/[^/]+\//, '');
  if (!/^resources\/[a-z0-9\-_.]+\.\d+\/?$/i.test(cleanSlug)) {
    throw new Error('Некорректный идентификатор мода');
  }
  const normalizedSlug = cleanSlug.endsWith('/') ? cleanSlug : `${cleanSlug}/`;
  const url = absoluteUrl(normalizedSlug);

  const cached = getCache(`detail:${normalizedSlug}`);
  if (cached) return cached;

  const html = await fetchHtml(url);

  const idMatch = normalizedSlug.match(/\.(\d+)\/$/);
  const id = idMatch ? idMatch[1] : '';

  const titleMatch = html.match(/<div class="resourceInfo">[\s\S]*?<h1>([\s\S]*?)<\/h1>/i)
    || html.match(/<h1[^>]*>([\s\S]*?)<\/h1>/i);
  let title = titleMatch ? stripTags(titleMatch[1]) : '';
  const versionMatch = html.match(/<h1[^>]*>[\s\S]*?<span class="muted">([\s\S]*?)<\/span>/i);
  const version = versionMatch ? stripTags(versionMatch[1]) : '';
  if (version && title.endsWith(version)) {
    title = title.slice(0, -version.length).trim();
  }

  const dlMatch = html.match(/href="(resources\/[^"]+\/download\?version=\d+)"/);
  const downloadPath = dlMatch ? dlMatch[1] : '';
  const downloadUrl = downloadPath ? absoluteUrl(downloadPath) : '';

  const fileSizeMatch = html.match(/<small class="minorText">([^<]*(?:KB|MB|GB|bytes)[^<]*)<\/small>/i);
  const fileSize = fileSizeMatch ? fileSizeMatch[1].trim() : '';

  const authorMatch = html.match(/<dl class="author">[\s\S]*?<a[^>]*>([\s\S]*?)<\/a>/i)
    || html.match(/href="resources\/authors\/[^"]+"[^>]*>([\s\S]*?)<\/a>/);
  const author = authorMatch ? stripTags(authorMatch[1]) : '';

  const totalDlMatch = html.match(/Total Downloads:\s*<\/dt>\s*<dd[^>]*>([^<]+)<\/dd>/i);
  const downloads = totalDlMatch ? totalDlMatch[1].trim() : '';

  const ratingMatch = html.match(/itemprop="average"[^>]*>([\d.]+)<\/span>/i);
  const rating = ratingMatch ? parseFloat(ratingMatch[1]) : 0;

  const iconMatch = html.match(/class="resourceIcon"[^>]*>[\s\S]*?<img[^>]+src="([^"]+)"/i);
  const icon = iconMatch
    ? absoluteUrl(iconMatch[1])
    : (id ? `${BASE_URL}/data/resource_icons/${Math.floor(Number(id) / 1000)}/${id}.jpg` : '');

  const descMatch = html.match(/<article><blockquote class="ugc baseHtml messageText">([\s\S]*?)<\/blockquote>/i);
  const descriptionHtml = descMatch ? sanitizeDescriptionHtml(descMatch[1]) : '';

  const images = [];
  const seenImgs = new Set();
  const imgRegex = /src="(attachments\/[^"]+)"/gi;
  let im;
  while ((im = imgRegex.exec(html)) !== null) {
    const abs = absoluteUrl(im[1]);
    if (!seenImgs.has(abs)) {
      seenImgs.add(abs);
      images.push(abs);
    }
  }

  const result = {
    id,
    slug: normalizedSlug,
    url,
    title: title || normalizedSlug,
    version,
    author,
    downloads,
    rating,
    fileSize,
    icon,
    images: images.slice(0, 12),
    downloadUrl,
    descriptionHtml,
  };

  setCache(`detail:${normalizedSlug}`, result);
  return result;
}

function sanitizeFilename(name) {
  const cleaned = String(name || 'mod.zip').replace(/[<>:"/\\|?*\x00-\x1f]/g, '_').trim();
  return cleaned.toLowerCase().endsWith('.zip') ? cleaned : `${cleaned}.zip`;
}

/**
 * Downloads a mod ZIP from beamng.com (following 302 redirect to Cloudflare R2).
 */
async function downloadModFile(downloadUrl, targetDir, fallbackName, onProgress) {
  if (!downloadUrl || !downloadUrl.startsWith('https://www.beamng.com/resources/')) {
    throw new Error('Недопустимая ссылка для скачивания (разрешён только beamng.com)');
  }

  fs.mkdirSync(targetDir, { recursive: true });

  const res = await fetch(downloadUrl, {
    headers: { 'User-Agent': USER_AGENT },
    redirect: 'follow',
    signal: AbortSignal.timeout(10 * 60 * 1000),
  });

  if (!res.ok) {
    throw new Error(`Ошибка скачивания: HTTP ${res.status}`);
  }

  // Extract filename from Content-Disposition or final R2 URL path
  let filename = '';
  const cd = res.headers.get('content-disposition') || '';
  const cdMatch = cd.match(/filename\*?=(?:UTF-8'')?"?([^";\r\n]+)"?/i);
  if (cdMatch) {
    filename = decodeURIComponent(cdMatch[1]);
  } else {
    try {
      const finalUrl = new URL(res.url);
      const base = path.posix.basename(finalUrl.pathname);
      if (base && base.toLowerCase().endsWith('.zip')) {
        filename = decodeURIComponent(base);
      }
    } catch {
      // ignore
    }
  }
  filename = sanitizeFilename(filename || fallbackName || `mod_${Date.now()}.zip`);

  const contentLength = parseInt(res.headers.get('content-length') || '0', 10) || 0;
  const finalPath = path.join(targetDir, filename);
  const tempPath = `${finalPath}.downloading`;

  let downloaded = 0;
  const nodeStream = Readable.fromWeb(res.body);
  nodeStream.on('data', chunk => {
    downloaded += chunk.length;
    if (onProgress) onProgress({ downloaded, total: contentLength, filename });
  });

  try {
    await pipeline(nodeStream, fs.createWriteStream(tempPath));
    fs.renameSync(tempPath, finalPath);
  } catch (err) {
    if (fs.existsSync(tempPath)) {
      try { fs.unlinkSync(tempPath); } catch { /* ignore */ }
    }
    throw err;
  }

  return { filename, fullPath: finalPath, size: downloaded };
}

module.exports = {
  CATEGORIES,
  ORDERS,
  listResources,
  searchResources,
  getResourceDetail,
  downloadModFile,
};
