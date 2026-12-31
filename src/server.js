'use strict';

const http = require('http');
const fs = require('fs');
const path = require('path');
const { URL } = require('url');
const beamng = require('./beamng');
const manager = require('./modManager');

const PORT = parseInt(process.env.PORT || '47821', 10);
const PUBLIC_DIR = path.join(__dirname, '..', 'public');

// Active and recent download jobs
const downloads = new Map();

const MIME_TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.js': 'application/javascript; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.jpg': 'image/jpeg',
  '.jpeg': 'image/jpeg',
  '.webp': 'image/webp',
  '.ico': 'image/x-icon',
};

function sendJson(res, status, data) {
  const body = JSON.stringify(data);
  res.writeHead(status, {
    'Content-Type': 'application/json; charset=utf-8',
    'Content-Length': Buffer.byteLength(body),
    'Cache-Control': 'no-store',
  });
  res.end(body);
}

function readBody(req) {
  return new Promise((resolve, reject) => {
    const chunks = [];
    let size = 0;
    req.on('data', chunk => {
      size += chunk.length;
      if (size > 1024 * 1024) {
        reject(new Error('Body too large'));
        req.destroy();
        return;
      }
      chunks.push(chunk);
    });
    req.on('end', () => {
      if (chunks.length === 0) return resolve({});
      try {
        resolve(JSON.parse(Buffer.concat(chunks).toString('utf8')));
      } catch {
        reject(new Error('Invalid JSON'));
      }
    });
    req.on('error', reject);
  });
}

function serveStatic(res, reqPath) {
  const clean = reqPath === '/' ? '/index.html' : reqPath;
  const resolved = path.normalize(path.join(PUBLIC_DIR, clean));
  if (!resolved.startsWith(PUBLIC_DIR)) {
    res.writeHead(403);
    res.end('Forbidden');
    return;
  }
  if (!fs.existsSync(resolved) || fs.statSync(resolved).isDirectory()) {
    res.writeHead(404);
    res.end('Not found');
    return;
  }
  const ext = path.extname(resolved).toLowerCase();
  res.writeHead(200, { 'Content-Type': MIME_TYPES[ext] || 'application/octet-stream' });
  fs.createReadStream(resolved).pipe(res);
}

async function startInstallJob(slug) {
  const paths = manager.getPaths();
  if (!paths.configured) {
    throw new Error('Сначала укажите папку BeamNG.drive в разделе «Настройки».');
  }

  const detail = await beamng.getResourceDetail(slug);
  if (!detail.downloadUrl) {
    throw new Error('У этого мода нет прямой ссылки на скачивание .zip');
  }

  const jobId = `job_${detail.id || Date.now()}_${Date.now()}`;
  const job = {
    id: jobId,
    resourceId: detail.id,
    slug: detail.slug,
    title: detail.title,
    icon: detail.icon,
    version: detail.version,
    status: 'downloading',
    downloaded: 0,
    total: 0,
    filename: '',
    error: '',
    startedAt: Date.now(),
  };
  downloads.set(jobId, job);

  // Run download asynchronously so API responds immediately
  beamng.downloadModFile(
    detail.downloadUrl,
    paths.modsDir,
    `${detail.id || 'mod'}.zip`,
    ({ downloaded, total, filename }) => {
      job.downloaded = downloaded;
      job.total = total;
      job.filename = filename;
    }
  )
    .then(result => {
      manager.registerInstalledMod(result.filename, {
        title: detail.title,
        version: detail.version,
        author: detail.author,
        sourceUrl: detail.url,
        icon: detail.icon,
        resourceId: detail.id,
      });
      job.status = 'done';
      job.filename = result.filename;
      job.downloaded = result.size;
      job.total = result.size;
    })
    .catch(err => {
      job.status = 'error';
      job.error = err.message || 'Ошибка загрузки';
    });

  return job;
}

async function handleApi(req, res, url) {
  const p = url.pathname;
  const method = req.method;

  try {
    // Metadata & config
    if (method === 'GET' && p === '/api/meta') {
      return sendJson(res, 200, {
        categories: beamng.CATEGORIES,
        orders: beamng.ORDERS,
        config: manager.getConfig(),
        paths: manager.getPaths(),
      });
    }

    if (method === 'POST' && p === '/api/config') {
      const body = await readBody(req);
      const updated = manager.saveConfig(body);
      return sendJson(res, 200, { config: updated, paths: manager.getPaths() });
    }

    if (method === 'POST' && p === '/api/config/autodetect') {
      const detected = {
        userDir: manager.detectBeamNGUserDir(),
        gameExe: manager.detectBeamNGExe(),
        beammpExe: manager.detectBeamMPExe(),
      };
      const updated = manager.saveConfig(detected);
      return sendJson(res, 200, { config: updated, paths: manager.getPaths() });
    }

    // Online catalog
    if (method === 'GET' && p === '/api/catalog') {
      const q = url.searchParams.get('q') || '';
      const page = url.searchParams.get('page') || '1';
      const category = url.searchParams.get('category') || '';
      const order = url.searchParams.get('order') || 'last_update';
      if (q.trim()) {
        const data = await beamng.searchResources({ query: q, category, order });
        return sendJson(res, 200, data);
      }
      const data = await beamng.listResources({ category, order, page });
      return sendJson(res, 200, data);
    }

    if (method === 'GET' && p === '/api/catalog/detail') {
      const slug = url.searchParams.get('slug') || '';
      const detail = await beamng.getResourceDetail(slug);
      return sendJson(res, 200, detail);
    }

    // Downloads & install
    if (method === 'POST' && p === '/api/install') {
      const body = await readBody(req);
      const job = await startInstallJob(body.slug);
      return sendJson(res, 202, job);
    }

    if (method === 'GET' && p === '/api/downloads') {
      const list = [...downloads.values()].sort((a, b) => b.startedAt - a.startedAt).slice(0, 20);
      return sendJson(res, 200, { downloads: list });
    }

    // Installed mods
    if (method === 'GET' && p === '/api/installed') {
      return sendJson(res, 200, manager.listInstalledMods());
    }

    if (method === 'POST' && p === '/api/installed/toggle') {
      const body = await readBody(req);
      return sendJson(res, 200, manager.toggleMod(body.filename, Boolean(body.enabled)));
    }

    if (method === 'POST' && p === '/api/installed/delete') {
      const body = await readBody(req);
      return sendJson(res, 200, manager.deleteMod(body.filename));
    }

    // Profiles
    if (method === 'GET' && p === '/api/profiles') {
      return sendJson(res, 200, manager.listProfiles());
    }

    if (method === 'POST' && p === '/api/profiles') {
      const body = await readBody(req);
      const profile = manager.createProfile(body.name, body.copyCurrent !== false);
      return sendJson(res, 201, profile);
    }

    if (method === 'POST' && p === '/api/profiles/activate') {
      const body = await readBody(req);
      return sendJson(res, 200, manager.activateProfile(body.id));
    }

    if (method === 'POST' && p === '/api/profiles/delete') {
      const body = await readBody(req);
      return sendJson(res, 200, manager.deleteProfile(body.id));
    }

    // Tools: conflicts, cache, folders, launch
    if (method === 'POST' && p === '/api/conflicts/scan') {
      return sendJson(res, 200, manager.checkConflicts());
    }

    if (method === 'POST' && p === '/api/cache/clear') {
      return sendJson(res, 200, manager.clearCache());
    }

    if (method === 'POST' && p === '/api/open-folder') {
      const body = await readBody(req);
      return sendJson(res, 200, manager.openFolder(body.target));
    }

    if (method === 'POST' && p === '/api/launch') {
      const body = await readBody(req);
      return sendJson(res, 200, manager.launchGame(body.mode));
    }

    return sendJson(res, 404, { error: 'Not found' });
  } catch (err) {
    return sendJson(res, 400, { error: err.message || 'Ошибка сервера' });
  }
}

const server = http.createServer((req, res) => {
  const url = new URL(req.url, `http://127.0.0.1:${PORT}`);
  if (url.pathname.startsWith('/api/')) {
    handleApi(req, res, url);
  } else {
    serveStatic(res, url.pathname);
  }
});

server.listen(PORT, '127.0.0.1', () => {
  console.log(`BeamMNG.Mods запущен: http://127.0.0.1:${PORT}`);
});
