'use strict';

const THEME_PRESETS = [
  { id: 'purple-cyber', name: 'Кибер-фиолет', c1: '#ff6b1a', c2: '#a855f7' },
  { id: 'beamng-neon', name: 'BeamNG Неон', c1: '#ff6b1a', c2: '#ffb800' },
  { id: 'fifine-violet', name: 'Аметист', c1: '#8b5cf6', c2: '#d946ef' },
  { id: 'cyan-wave', name: 'Циан-волна', c1: '#06b6d4', c2: '#6366f1' },
  { id: 'emerald', name: 'Изумруд', c1: '#10b981', c2: '#06b6d4' },
  { id: 'crimson', name: 'Алый', c1: '#ef4444', c2: '#ec4899' },
  { id: 'sunset', name: 'Закат', c1: '#f97316', c2: '#ec4899' },
  { id: 'ice', name: 'Лёд', c1: '#38bdf8', c2: '#e2e8f0' },
];

const DEFAULT_THEME = {
  themePreset: 'purple-cyber',
  accent1: '#ff6b1a',
  accent2: '#a855f7',
  bgOpacity: 88,
  neonEnabled: true,
  neonIntensity: 70,
  neonBorderWidth: 2,
  cornerRadius: 16,
};

const state = {
  view: 'catalog',
  category: '',
  order: 'last_update',
  page: 1,
  totalPages: 1,
  query: '',
  categories: [],
  orders: [],
  installedMods: [],
  activeProfile: 'default',
  profiles: [],
  dlTimer: null,
  launchMode: 'steam',
  theme: { ...DEFAULT_THEME },
  modUpdates: new Map(), // filename -> ModUpdateItem
};

function applyTheme(theme) {
  const t = { ...DEFAULT_THEME, ...theme };
  state.theme = t;
  const root = document.documentElement;
  root.style.setProperty('--accent1', t.accent1);
  root.style.setProperty('--accent2', t.accent2);
  root.style.setProperty('--bg-alpha', (t.bgOpacity / 100).toFixed(2));
  root.style.setProperty('--panel-alpha', Math.min(0.95, Math.max(0.35, (t.bgOpacity / 100) * 0.88)).toFixed(2));
  root.style.setProperty('--neon-width', `${t.neonBorderWidth}px`);
  root.style.setProperty('--neon-glow', (t.neonIntensity / 100).toFixed(2));
  root.style.setProperty('--win-radius', `${t.cornerRadius}px`);

  const frame = $('#windowFrame');
  if (frame) frame.classList.toggle('neon-on', Boolean(t.neonEnabled));
}

function renderThemePresets() {
  const box = $('#themePresets');
  if (!box) return;
  box.innerHTML = THEME_PRESETS.map(p => `
    <button class="preset-btn ${state.theme.themePreset === p.id ? 'active' : ''}" data-preset="${p.id}">
      <span class="preset-swatch" style="background:linear-gradient(135deg,${p.c1},${p.c2})"></span>
      <span>${escapeHtml(p.name)}</span>
    </button>
  `).join('');
  box.querySelectorAll('.preset-btn').forEach(btn => {
    btn.addEventListener('click', () => {
      const p = THEME_PRESETS.find(x => x.id === btn.dataset.preset);
      if (!p) return;
      state.theme.themePreset = p.id;
      state.theme.accent1 = p.c1;
      state.theme.accent2 = p.c2;
      syncThemeInputs();
      applyTheme(state.theme);
      renderThemePresets();
    });
  });
}

function syncThemeInputs() {
  const t = state.theme;
  if ($('#cfgAccent1')) $('#cfgAccent1').value = t.accent1;
  if ($('#cfgAccent2')) $('#cfgAccent2').value = t.accent2;
  if ($('#cfgBgOpacity')) $('#cfgBgOpacity').value = t.bgOpacity;
  if ($('#valBgOpacity')) $('#valBgOpacity').textContent = `${t.bgOpacity}%`;
  if ($('#cfgNeonEnabled')) $('#cfgNeonEnabled').checked = Boolean(t.neonEnabled);
  if ($('#cfgNeonIntensity')) $('#cfgNeonIntensity').value = t.neonIntensity;
  if ($('#valNeonIntensity')) $('#valNeonIntensity').textContent = `${t.neonIntensity}%`;
  if ($('#cfgNeonWidth')) $('#cfgNeonWidth').value = t.neonBorderWidth;
  if ($('#valNeonWidth')) $('#valNeonWidth').textContent = `${t.neonBorderWidth} px`;
  if ($('#cfgCornerRadius')) $('#cfgCornerRadius').value = t.cornerRadius;
  if ($('#valCornerRadius')) $('#valCornerRadius').textContent = `${t.cornerRadius} px`;
}

function setLaunchModeUI(mode) {
  state.launchMode = mode === 'exe' ? 'exe' : 'steam';
  $$('#launchModeGroup .seg-btn').forEach(b => {
    b.classList.toggle('active', b.dataset.mode === state.launchMode);
  });
}

const $ = sel => document.querySelector(sel);
const $$ = sel => document.querySelectorAll(sel);

function formatBytes(bytes) {
  if (!bytes) return '0 Б';
  const units = ['Б', 'КБ', 'МБ', 'ГБ'];
  let i = 0;
  let n = bytes;
  while (n >= 1024 && i < units.length - 1) { n /= 1024; i++; }
  return `${n.toFixed(i === 0 ? 0 : 1)} ${units[i]}`;
}

function escapeHtml(str) {
  return String(str || '').replace(/[&<>"']/g, ch => ({
    '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;',
  }[ch]));
}

function toast(msg, type = 'info') {
  const el = document.createElement('div');
  el.className = `toast ${type}`;
  el.textContent = msg;
  $('#toasts').appendChild(el);
  setTimeout(() => el.remove(), 3800);
}

async function api(path, options = {}) {
  const res = await fetch(path, {
    headers: { 'Content-Type': 'application/json' },
    ...options,
  });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new Error(data.error || `HTTP ${res.status}`);
  return data;
}

// --- Navigation ---
function switchView(view) {
  state.view = view;
  $$('.nav-btn').forEach(b => b.classList.toggle('active', b.dataset.view === view));
  $$('.view').forEach(v => v.classList.toggle('active', v.id === `view-${view}`));
  if (view === 'installed') loadInstalled();
  if (view === 'profiles') loadProfiles();
  if (view === 'downloads') loadDownloads();
  if (view === 'settings') loadMeta();
}

// --- Meta & Settings ---
async function loadMeta() {
  try {
    const data = await api('/api/meta');
    state.categories = data.categories;
    state.orders = data.orders;
    renderCategoryChips();
    renderOrderSelect();

    const cfg = data.config || {};
    $('#cfgUserDir').value = cfg.userDir || '';
    $('#cfgGameExe').value = cfg.gameExe || '';
    $('#cfgBeammpExe').value = cfg.beammpExe || '';
    $('#cfgLaunchArgs').value = cfg.launchArgs || '';
    setLaunchModeUI(cfg.launchMode || 'steam');

    applyTheme({
      themePreset: cfg.themePreset || DEFAULT_THEME.themePreset,
      accent1: cfg.accent1 || DEFAULT_THEME.accent1,
      accent2: cfg.accent2 || DEFAULT_THEME.accent2,
      bgOpacity: cfg.bgOpacity ?? DEFAULT_THEME.bgOpacity,
      neonEnabled: cfg.neonEnabled ?? DEFAULT_THEME.neonEnabled,
      neonIntensity: cfg.neonIntensity ?? DEFAULT_THEME.neonIntensity,
      neonBorderWidth: cfg.neonBorderWidth ?? DEFAULT_THEME.neonBorderWidth,
      cornerRadius: cfg.cornerRadius ?? DEFAULT_THEME.cornerRadius,
    });
    syncThemeInputs();
    renderThemePresets();
  } catch (err) {
    toast(`Ошибка загрузки настроек: ${err.message}`, 'err');
  }
}

function renderCategoryChips() {
  const box = $('#categoryChips');
  box.innerHTML = state.categories.map(c =>
    `<button class="chip ${c.slug === state.category ? 'active' : ''}" data-cat="${escapeHtml(c.slug)}">${escapeHtml(c.name)}</button>`
  ).join('');
  box.querySelectorAll('.chip').forEach(btn => {
    btn.addEventListener('click', () => {
      state.category = btn.dataset.cat;
      state.query = '';
      state.page = 1;
      $('#catalogSearch').value = '';
      $('#btnClearSearch').classList.add('hidden');
      renderCategoryChips();
      loadCatalog();
    });
  });
}

function renderOrderSelect() {
  const sel = $('#catalogOrder');
  if (sel.options.length === 0) {
    sel.innerHTML = state.orders.map(o => `<option value="${escapeHtml(o.key)}">${escapeHtml(o.name)}</option>`).join('');
  }
  sel.value = state.order;
}

// --- Catalog ---
async function loadCatalog() {
  const status = $('#catalogStatus');
  const grid = $('#catalogGrid');
  status.textContent = 'Загрузка каталога с beamng.com…';
  grid.innerHTML = '';

  const params = new URLSearchParams({
    category: state.category,
    order: state.order,
    page: String(state.page),
  });
  if (state.query) params.set('q', state.query);

  try {
    const data = await api(`/api/catalog?${params.toString()}`);
    state.totalPages = data.totalPages || 1;
    status.textContent = state.query
      ? `Результаты поиска «${state.query}»: найдено ${data.items.length}${data.note ? ` · ${data.note}` : ''}`
      : `Показано модов: ${data.items.length} · Страница ${state.page} из ${state.totalPages}`;

    if (data.items.length === 0) {
      grid.innerHTML = '<div class="card empty-state" style="grid-column:1/-1">Ничего не найдено.</div>';
    } else {
      grid.innerHTML = data.items.map(item => `
        <article class="mod-card">
          <div class="mod-card-head" data-open="${escapeHtml(item.slug)}">
            <img class="mod-icon" src="${escapeHtml(item.icon)}" alt="" loading="lazy" onerror="this.style.visibility='hidden'" />
            <div class="mod-info">
              <div class="mod-title">${escapeHtml(item.title)}</div>
              <div class="mod-meta">${escapeHtml(item.author || 'Автор')}${item.version ? ` · v${escapeHtml(item.version)}` : ''}${item.category ? ` · ${escapeHtml(item.category)}` : ''}</div>
            </div>
          </div>
          <div class="mod-tag">${escapeHtml(item.tagline || 'Нажмите, чтобы открыть описание и скриншоты.')}</div>
          <div class="mod-stats">
            <span>${item.rating ? `<span class="rating">★ ${item.rating.toFixed(1)}</span>` : '—'}</span>
            <span>${item.downloads ? `↓ ${escapeHtml(item.downloads)}` : escapeHtml(item.updated || '')}</span>
          </div>
          <div class="mod-actions">
            <button class="btn btn-primary btn-sm" data-install="${escapeHtml(item.slug)}">Установить</button>
            <button class="btn btn-secondary btn-sm" data-open="${escapeHtml(item.slug)}">Подробнее</button>
          </div>
        </article>
      `).join('');

      grid.querySelectorAll('[data-open]').forEach(el => {
        el.addEventListener('click', () => openModModal(el.dataset.open));
      });
      grid.querySelectorAll('[data-install]').forEach(el => {
        el.addEventListener('click', () => installMod(el.dataset.install));
      });
    }

    $('#pageInfo').textContent = `Стр. ${state.page} / ${state.totalPages}`;
    $('#btnPrevPage').disabled = state.page <= 1 || Boolean(state.query);
    $('#btnNextPage').disabled = state.page >= state.totalPages || Boolean(state.query);
  } catch (err) {
    status.textContent = '';
    grid.innerHTML = `<div class="card empty-state" style="grid-column:1/-1">Ошибка загрузки: ${escapeHtml(err.message)}</div>`;
  }
}

async function openModModal(slug) {
  const modal = $('#modModal');
  const body = $('#modalBody');
  modal.classList.remove('hidden');
  body.innerHTML = '<div class="empty-state">Загрузка страницы мода…</div>';

  try {
    const d = await api(`/api/catalog/detail?slug=${encodeURIComponent(slug)}`);
    const gallery = d.images && d.images.length
      ? `<div class="modal-gallery">${d.images.map(src => `<a href="${escapeHtml(src)}" target="_blank" rel="noopener"><img src="${escapeHtml(src)}" loading="lazy" /></a>`).join('')}</div>`
      : '';

    body.innerHTML = `
      <div class="modal-header">
        <img src="${escapeHtml(d.icon)}" alt="" onerror="this.style.visibility='hidden'" />
        <div style="flex:1;min-width:0">
          <h2>${escapeHtml(d.title)}</h2>
          <div class="muted">
            ${escapeHtml(d.author || 'Автор')}
            ${d.version ? ` · v${escapeHtml(d.version)}` : ''}
            ${d.fileSize ? ` · ${escapeHtml(d.fileSize)}` : ''}
            ${d.downloads ? ` · ↓ ${escapeHtml(d.downloads)}` : ''}
            ${d.rating ? ` · ★ ${d.rating.toFixed(1)}` : ''}
          </div>
          <div class="actions-row" style="margin-top:10px">
            <button class="btn btn-primary" id="modalInstallBtn" ${d.downloadUrl ? '' : 'disabled'}>${d.downloadUrl ? 'Установить мод' : 'Нет прямой ссылки'}</button>
            <a class="btn btn-secondary" href="${escapeHtml(d.url)}" target="_blank" rel="noopener">Открыть на beamng.com ↗</a>
          </div>
        </div>
      </div>
      ${gallery}
      <div class="modal-desc">${d.descriptionHtml || '<span class="muted">Описание отсутствует.</span>'}</div>
    `;

    const installBtn = $('#modalInstallBtn');
    if (installBtn && d.downloadUrl) {
      installBtn.addEventListener('click', () => installMod(d.slug));
    }
  } catch (err) {
    body.innerHTML = `<div class="empty-state">Ошибка: ${escapeHtml(err.message)}</div>`;
  }
}

async function installMod(slug) {
  try {
    const job = await api('/api/install', {
      method: 'POST',
      body: JSON.stringify({ slug }),
    });
    toast(`Скачивание запущено: ${job.title}`, 'ok');
    pollDownloads();
  } catch (err) {
    toast(`Не удалось установить: ${err.message}`, 'err');
  }
}

// --- Downloads ---
async function loadDownloads() {
  try {
    const data = await api('/api/downloads');
    const activeCount = data.downloads.filter(d => d.status === 'downloading').length;
    const badge = $('#dlCount');
    badge.textContent = String(activeCount);
    badge.classList.toggle('hidden', activeCount === 0);

    const list = $('#downloadsList');
    if (data.downloads.length === 0) {
      list.innerHTML = '<div class="card empty-state">Пока нет загрузок.</div>';
      return;
    }

    list.innerHTML = data.downloads.map(d => {
      const pct = d.total > 0 ? Math.min(100, Math.round((d.downloaded / d.total) * 100)) : (d.status === 'done' ? 100 : 0);
      const statusText = d.status === 'done'
        ? `Готово · ${escapeHtml(d.filename)} (${formatBytes(d.downloaded)})`
        : d.status === 'error'
          ? `Ошибка: ${escapeHtml(d.error)}`
          : `Скачивание… ${formatBytes(d.downloaded)}${d.total ? ` / ${formatBytes(d.total)} (${pct}%)` : ''}`;

      return `
        <div class="list-row">
          <img class="row-icon" src="${escapeHtml(d.icon)}" alt="" onerror="this.style.visibility='hidden'" />
          <div class="row-main">
            <div class="row-title">${escapeHtml(d.title)}</div>
            <div class="row-sub">${statusText}</div>
            ${d.status === 'downloading' ? `<div class="progress"><div class="progress-fill" style="width:${pct || 15}%"></div></div>` : ''}
          </div>
        </div>
      `;
    }).join('');

    return activeCount;
  } catch {
    return 0;
  }
}

function pollDownloads() {
  if (state.dlTimer) return;
  const tick = async () => {
    const active = await loadDownloads();
    if (active > 0) {
      state.dlTimer = setTimeout(tick, 900);
    } else {
      state.dlTimer = null;
      loadInstalled();
    }
  };
  tick();
}

// --- Installed ---
async function loadInstalled() {
  try {
    const data = await api('/api/installed');
    state.installedMods = data.mods || [];
    $('#installedCount').textContent = String(data.enabledCount || 0);

    if (!data.configured) {
      $('#installedSummary').textContent = 'Папка BeamNG.drive не найдена. Укажите её в Настройках.';
      $('#installedList').innerHTML = '<div class="card empty-state">Перейдите в «Настройки» и задайте путь к пользовательской папке BeamNG.drive.</div>';
      return;
    }

    $('#installedSummary').textContent = `Включено: ${data.enabledCount} из ${data.mods.length} · Общий размер: ${formatBytes(data.totalSize)}`;
    renderInstalledList();
  } catch (err) {
    toast(`Ошибка чтения mods: ${err.message}`, 'err');
  }
}

function renderInstalledList() {
  const filter = ($('#installedFilter').value || '').trim().toLowerCase();
  const filtered = state.installedMods.filter(m =>
    !filter || m.title.toLowerCase().includes(filter) || m.filename.toLowerCase().includes(filter)
  );

  const list = $('#installedList');
  if (filtered.length === 0) {
    list.innerHTML = '<div class="card empty-state">Модов не найдено.</div>';
    return;
  }

  list.innerHTML = filtered.map(m => {
    const upd = state.modUpdates.get(m.filename);
    const updBtn = upd
      ? `<button class="btn btn-primary btn-sm" data-update-slug="${escapeHtml(upd.slug)}" data-update-file="${escapeHtml(m.filename)}" title="Доступна версия ${escapeHtml(upd.latestVersion)}">Обновить → v${escapeHtml(upd.latestVersion)}</button>`
      : '';
    return `
    <div class="list-row ${m.enabled ? '' : 'disabled'}">
      <label class="switch" title="${m.enabled ? 'Выключить' : 'Включить'}">
        <input type="checkbox" ${m.enabled ? 'checked' : ''} data-toggle="${escapeHtml(m.filename)}" />
        <span class="slider"></span>
      </label>
      ${m.icon ? `<img class="row-icon" src="${escapeHtml(m.icon)}" alt="" onerror="this.style.display='none'" />` : '<div class="row-icon"></div>'}
      <div class="row-main">
        <div class="row-title">${escapeHtml(m.title)}</div>
        <div class="row-sub">${escapeHtml(m.filename)} · ${formatBytes(m.size)}${m.author ? ` · ${escapeHtml(m.author)}` : ''}${m.version ? ` · v${escapeHtml(m.version)}` : ''}</div>
      </div>
      ${updBtn}
      ${m.sourceUrl ? `<a class="btn btn-secondary btn-sm" href="${escapeHtml(m.sourceUrl)}" target="_blank" rel="noopener">↗</a>` : ''}
      <button class="btn btn-danger btn-sm" data-delete="${escapeHtml(m.filename)}">Удалить</button>
    </div>
  `;
  }).join('');

  list.querySelectorAll('[data-update-slug]').forEach(el => {
    el.addEventListener('click', async () => {
      const slug = el.dataset.updateSlug;
      const fname = el.dataset.updateFile;
      el.disabled = true;
      el.textContent = 'Загрузка…';
      await installMod(slug);
      state.modUpdates.delete(fname);
      if (window.syncModUpdatesButton) window.syncModUpdatesButton();
      renderInstalledList();
    });
  });

  list.querySelectorAll('[data-toggle]').forEach(el => {
    el.addEventListener('change', async () => {
      try {
        await api('/api/installed/toggle', {
          method: 'POST',
          body: JSON.stringify({ filename: el.dataset.toggle, enabled: el.checked }),
        });
        loadInstalled();
      } catch (err) {
        toast(`Ошибка переключения: ${err.message}`, 'err');
        el.checked = !el.checked;
      }
    });
  });

  list.querySelectorAll('[data-delete]').forEach(el => {
    el.addEventListener('click', async () => {
      const filename = el.dataset.delete;
      if (!confirm(`Удалить ${filename} с диска?`)) return;
      try {
        await api('/api/installed/delete', {
          method: 'POST',
          body: JSON.stringify({ filename }),
        });
        toast(`Удалён: ${filename}`, 'ok');
        loadInstalled();
      } catch (err) {
        toast(`Ошибка удаления: ${err.message}`, 'err');
      }
    });
  });
}

// --- Profiles ---
async function loadProfiles() {
  try {
    const data = await api('/api/profiles');
    state.activeProfile = data.activeProfile;
    state.profiles = data.profiles;

    const activeObj = data.profiles.find(p => p.id === data.activeProfile);
    $('#sidebarProfile').textContent = activeObj ? activeObj.name : 'Основной';

    const grid = $('#profilesGrid');
    grid.innerHTML = data.profiles.map(p => {
      const isActive = p.id === data.activeProfile;
      return `
        <div class="profile-card ${isActive ? 'active' : ''}">
          <div class="profile-head">
            <div class="profile-name">${escapeHtml(p.name)}</div>
            ${isActive ? '<span class="pill">АКТИВЕН</span>' : ''}
          </div>
          <div class="muted">Модов в профиле: ${p.mods.length}</div>
          <div class="actions-row">
            ${isActive ? '' : `<button class="btn btn-primary btn-sm" data-activate="${escapeHtml(p.id)}">Активировать</button>`}
            ${p.id === 'default' ? '' : `<button class="btn btn-danger btn-sm" data-del-profile="${escapeHtml(p.id)}">Удалить</button>`}
          </div>
        </div>
      `;
    }).join('');

    grid.querySelectorAll('[data-activate]').forEach(el => {
      el.addEventListener('click', async () => {
        try {
          const res = await api('/api/profiles/activate', {
            method: 'POST',
            body: JSON.stringify({ id: el.dataset.activate }),
          });
          toast(`Профиль переключён (перемещено модов: ${res.moved})`, 'ok');
          loadProfiles();
          loadInstalled();
        } catch (err) {
          toast(`Ошибка: ${err.message}`, 'err');
        }
      });
    });

    grid.querySelectorAll('[data-del-profile]').forEach(el => {
      el.addEventListener('click', async () => {
        if (!confirm('Удалить профиль? Сами файлы модов останутся на диске.')) return;
        try {
          await api('/api/profiles/delete', {
            method: 'POST',
            body: JSON.stringify({ id: el.dataset.delProfile }),
          });
          toast('Профиль удалён', 'ok');
          loadProfiles();
        } catch (err) {
          toast(`Ошибка: ${err.message}`, 'err');
        }
      });
    });
  } catch (err) {
    toast(`Ошибка профилей: ${err.message}`, 'err');
  }
}

// --- Conflicts ---
async function scanConflicts() {
  const box = $('#conflictsResult');
  box.innerHTML = '<div class="empty-state">Сканирование zip-архивов…</div>';
  try {
    const res = await api('/api/conflicts/scan', { method: 'POST' });
    if (!res.configured) {
      box.innerHTML = '<div class="empty-state">Папка BeamNG.drive не настроена.</div>';
      return;
    }
    if (res.totalConflicts === 0) {
      box.innerHTML = `<div class="empty-state" style="color:var(--green)">✓ Конфликтов не найдено (проверено модов: ${res.scannedMods}).</div>`;
      return;
    }

    const pairsHtml = res.pairs.slice(0, 15).map(p =>
      `<div class="conflict-item"><strong>${escapeHtml(p.modA)}</strong> ↔ <strong>${escapeHtml(p.modB)}</strong> <span class="muted">(${p.count} общ. файлов)</span></div>`
    ).join('');

    const itemsHtml = res.conflicts.slice(0, 80).map(c =>
      `<div class="conflict-item">
        <div class="conflict-path">${escapeHtml(c.path)}</div>
        <div class="conflict-mods">${c.mods.map(escapeHtml).join(' · ')}</div>
      </div>`
    ).join('');

    box.innerHTML = `
      <div style="margin-bottom:14px"><strong>Найдено конфликтов: ${res.totalConflicts}</strong> (проверено модов: ${res.scannedMods})</div>
      ${pairsHtml ? `<h3 style="margin:10px 0 6px;font-size:14px">Самые конфликтные пары</h3>${pairsHtml}` : ''}
      <h3 style="margin:16px 0 6px;font-size:14px">Совпадающие файлы (первые 80)</h3>
      ${itemsHtml}
    `;
  } catch (err) {
    box.innerHTML = `<div class="empty-state">Ошибка: ${escapeHtml(err.message)}</div>`;
  }
}

// --- Bind events ---
function bindEvents() {
  $$('.nav-btn').forEach(btn => {
    btn.addEventListener('click', () => switchView(btn.dataset.view));
  });

  const doSearch = () => {
    state.query = ($('#catalogSearch').value || '').trim();
    state.page = 1;
    $('#btnClearSearch').classList.toggle('hidden', !state.query);
    loadCatalog();
  };
  $('#btnSearch').addEventListener('click', doSearch);
  $('#catalogSearch').addEventListener('keydown', e => { if (e.key === 'Enter') doSearch(); });
  $('#btnClearSearch').addEventListener('click', () => {
    $('#catalogSearch').value = '';
    doSearch();
  });

  $('#catalogOrder').addEventListener('change', e => {
    state.order = e.target.value;
    state.page = 1;
    loadCatalog();
  });

  $('#btnPrevPage').addEventListener('click', () => {
    if (state.page > 1) { state.page--; loadCatalog(); window.scrollTo(0, 0); }
  });
  $('#btnNextPage').addEventListener('click', () => {
    if (state.page < state.totalPages) { state.page++; loadCatalog(); window.scrollTo(0, 0); }
  });

  $('#installedFilter').addEventListener('input', renderInstalledList);
  $('#btnRefreshInstalled').addEventListener('click', loadInstalled);
  $('#btnOpenMods').addEventListener('click', () => api('/api/open-folder', { method: 'POST', body: JSON.stringify({ target: 'mods' }) }).catch(e => toast(e.message, 'err')));

  const syncModUpdatesButton = () => {
    const btn = $('#btnCheckModUpdates');
    if (!btn) return;
    const count = state.modUpdates.size;
    if (count > 0) {
      btn.textContent = `Установить обновления (${count})`;
      btn.classList.remove('btn-secondary');
      btn.classList.add('btn-primary');
    } else {
      btn.textContent = 'Проверить обновления';
      btn.classList.remove('btn-primary');
      btn.classList.add('btn-secondary');
    }
  };
  window.syncModUpdatesButton = syncModUpdatesButton;

  $('#btnCheckModUpdates').addEventListener('click', async () => {
    const btn = $('#btnCheckModUpdates');
    // If updates were already found, this button becomes "Install updates (N)"
    if (state.modUpdates.size > 0) {
      const pending = [...state.modUpdates.values()];
      btn.disabled = true;
      btn.textContent = 'Запуск загрузок…';
      for (const u of pending) {
        await installMod(u.slug);
        state.modUpdates.delete(u.filename);
      }
      btn.disabled = false;
      syncModUpdatesButton();
      renderInstalledList();
      toast(`Запущено обновление модов: ${pending.length}`, 'ok');
      return;
    }

    btn.disabled = true;
    btn.textContent = 'Проверка…';
    try {
      const res = await api('/api/installed/check-updates', { method: 'POST' });
      state.modUpdates.clear();
      for (const u of (res.updates || [])) {
        state.modUpdates.set(u.filename, u);
      }
      syncModUpdatesButton();
      renderInstalledList();
      if (state.modUpdates.size > 0) {
        toast(`Найдено обновлений: ${state.modUpdates.size}`, 'ok');
      } else {
        toast(`Все моды актуальны (проверено: ${res.checked}${res.skipped ? `, без ссылки: ${res.skipped}` : ''})`, 'ok');
      }
    } catch (err) {
      toast(`Ошибка проверки модов: ${err.message}`, 'err');
      syncModUpdatesButton();
    } finally {
      btn.disabled = false;
    }
  });

  $('#btnCreateProfile').addEventListener('click', async () => {
    const name = $('#newProfileName').value.trim();
    if (!name) return toast('Введите название профиля', 'err');
    try {
      await api('/api/profiles', {
        method: 'POST',
        body: JSON.stringify({ name, copyCurrent: $('#newProfileCopy').checked }),
      });
      $('#newProfileName').value = '';
      toast(`Профиль «${name}» создан`, 'ok');
      loadProfiles();
    } catch (err) {
      toast(err.message, 'err');
    }
  });

  $('#btnScanConflicts').addEventListener('click', scanConflicts);
  $('#btnRefreshDownloads').addEventListener('click', loadDownloads);

  $('#btnSaveConfig').addEventListener('click', async () => {
    try {
      await api('/api/config', {
        method: 'POST',
        body: JSON.stringify({
          userDir: $('#cfgUserDir').value.trim(),
          gameExe: $('#cfgGameExe').value.trim(),
          beammpExe: $('#cfgBeammpExe').value.trim(),
          launchMode: state.launchMode,
          launchArgs: $('#cfgLaunchArgs').value.trim(),
          ...state.theme,
        }),
      });
      toast('Настройки и тема сохранены', 'ok');
      loadInstalled();
    } catch (err) {
      toast(err.message, 'err');
    }
  });

  // Launch mode segmented toggle
  $$('#launchModeGroup .seg-btn').forEach(btn => {
    btn.addEventListener('click', () => setLaunchModeUI(btn.dataset.mode));
  });

  // Quick launch arg chips
  $$('.mini-chip').forEach(chip => {
    chip.addEventListener('click', () => {
      const inp = $('#cfgLaunchArgs');
      const arg = chip.dataset.arg;
      if (!inp.value.includes(arg)) {
        inp.value = `${inp.value.trim()} ${arg}`.trim();
      }
    });
  });

  // Native file/folder pickers
  const pickTo = async (endpoint, title, inputSel) => {
    try {
      const res = await api(endpoint, { method: 'POST', body: JSON.stringify({ title }) });
      if (res.path) $(inputSel).value = res.path;
    } catch (err) {
      toast(err.message, 'err');
    }
  };
  $('#btnPickUserDir').addEventListener('click', () => pickTo('/api/dialog/pick-folder', 'Выберите пользовательскую папку BeamNG.drive', '#cfgUserDir'));
  $('#btnPickGameExe').addEventListener('click', () => pickTo('/api/dialog/pick-exe', 'Выберите BeamNG.drive.exe', '#cfgGameExe'));
  $('#btnPickBeammpExe').addEventListener('click', () => pickTo('/api/dialog/pick-exe', 'Выберите BeamMP-Launcher.exe', '#cfgBeammpExe'));

  // Theme live controls
  $('#cfgAccent1').addEventListener('input', e => {
    state.theme.themePreset = 'custom';
    state.theme.accent1 = e.target.value;
    applyTheme(state.theme);
    renderThemePresets();
  });
  $('#cfgAccent2').addEventListener('input', e => {
    state.theme.themePreset = 'custom';
    state.theme.accent2 = e.target.value;
    applyTheme(state.theme);
    renderThemePresets();
  });
  $('#btnSwapColors').addEventListener('click', () => {
    const tmp = state.theme.accent1;
    state.theme.accent1 = state.theme.accent2;
    state.theme.accent2 = tmp;
    state.theme.themePreset = 'custom';
    syncThemeInputs();
    applyTheme(state.theme);
    renderThemePresets();
  });
  $('#cfgBgOpacity').addEventListener('input', e => {
    state.theme.bgOpacity = Number(e.target.value);
    $('#valBgOpacity').textContent = `${state.theme.bgOpacity}%`;
    applyTheme(state.theme);
  });
  $('#cfgNeonEnabled').addEventListener('change', e => {
    state.theme.neonEnabled = e.target.checked;
    applyTheme(state.theme);
  });
  $('#cfgNeonIntensity').addEventListener('input', e => {
    state.theme.neonIntensity = Number(e.target.value);
    $('#valNeonIntensity').textContent = `${state.theme.neonIntensity}%`;
    applyTheme(state.theme);
  });
  $('#cfgNeonWidth').addEventListener('input', e => {
    state.theme.neonBorderWidth = Number(e.target.value);
    $('#valNeonWidth').textContent = `${state.theme.neonBorderWidth} px`;
    applyTheme(state.theme);
  });
  $('#cfgCornerRadius').addEventListener('input', e => {
    state.theme.cornerRadius = Number(e.target.value);
    $('#valCornerRadius').textContent = `${state.theme.cornerRadius} px`;
    applyTheme(state.theme);
  });
  $('#btnResetTheme').addEventListener('click', () => {
    applyTheme({ ...DEFAULT_THEME });
    syncThemeInputs();
    renderThemePresets();
    toast('Тема сброшена', 'info');
  });

  // Maintenance folder buttons
  $('#btnOpenModsSettings').addEventListener('click', () => api('/api/open-folder', { method: 'POST', body: JSON.stringify({ target: 'mods' }) }).catch(e => toast(e.message, 'err')));
  $('#btnOpenDisabled').addEventListener('click', () => api('/api/open-folder', { method: 'POST', body: JSON.stringify({ target: 'disabled' }) }).catch(e => toast(e.message, 'err')));
  $('#btnOpenConfig').addEventListener('click', () => api('/api/open-folder', { method: 'POST', body: JSON.stringify({ target: 'config' }) }).catch(e => toast(e.message, 'err')));

  // Custom frameless titlebar controls
  const titlebar = $('#titlebar');
  titlebar.addEventListener('mousedown', e => {
    if (e.button === 0 && !e.target.closest('.titlebar-controls')) {
      api('/api/window/drag', { method: 'POST' }).catch(() => {});
    }
  });
  titlebar.addEventListener('dblclick', e => {
    if (!e.target.closest('.titlebar-controls')) {
      api('/api/window/toggle-maximize', { method: 'POST' }).catch(() => {});
    }
  });
  $('#btnWinMin').addEventListener('click', () => api('/api/window/minimize', { method: 'POST' }).catch(() => {}));
  $('#btnWinMax').addEventListener('click', () => api('/api/window/toggle-maximize', { method: 'POST' }).catch(() => {}));
  $('#btnWinClose').addEventListener('click', () => api('/api/window/close', { method: 'POST' }).catch(() => {}));
  const openGh = () => api('/api/open-github', { method: 'POST' }).catch(() => {});
  $('#btnOpenGitHub').addEventListener('click', openGh);
  $('#btnOpenGitHubSettings').addEventListener('click', openGh);

  // --- In-app Auto-Updater ---
  let pendingUpdate = null;
  let updatePollTimer = null;

  const checkUpdates = async (silent = false) => {
    const statusEl = $('#updateStatusText');
    if (statusEl && !silent) statusEl.textContent = 'Проверка обновлений на GitHub…';
    try {
      const info = await api('/api/update/check');
      if (statusEl) {
        statusEl.textContent = info.hasUpdate
          ? `Доступна новая версия: ${info.latestVersion} (у вас ${info.currentVersion})`
          : `У вас актуальная версия (${info.currentVersion})`;
      }
      if (info.hasUpdate && info.assetUrl) {
        pendingUpdate = info;
        $('#updateTitle').textContent = `Доступно обновление ${info.latestVersion}`;
        $('#updateSub').textContent = `Текущая: ${info.currentVersion} · Размер: ${formatBytes(info.assetSize)}. Скачается и установится автоматически.`;
        $('#updateBanner').classList.remove('hidden');
        $('#btnDoUpdate').disabled = false;
        $('#btnDoUpdate').textContent = 'Обновить';
        $('#updateProgressWrap').classList.add('hidden');
      } else if (!silent) {
        toast(info.hasUpdate ? `Вышла ${info.latestVersion}, но готового .exe в релизе нет — откройте GitHub.` : `У вас последняя версия (${info.currentVersion})`, 'ok');
      }
    } catch (err) {
      if (statusEl && !silent) statusEl.textContent = `Ошибка проверки: ${err.message}`;
      if (!silent) toast(`Ошибка проверки обновлений: ${err.message}`, 'err');
    }
  };

  const pollUpdateProgress = () => {
    if (updatePollTimer) return;
    const tick = async () => {
      try {
        const p = await api('/api/update/progress');
        const pct = p.total > 0 ? Math.min(100, Math.round((p.downloaded / p.total) * 100)) : 10;
        $('#updateProgressWrap').classList.remove('hidden');
        $('#updateProgressFill').style.width = `${pct}%`;

        if (p.status === 'downloading') {
          $('#updateSub').textContent = `Загрузка ${p.version}… ${formatBytes(p.downloaded)}${p.total ? ` / ${formatBytes(p.total)} (${pct}%)` : ''}`;
          updatePollTimer = setTimeout(tick, 350);
        } else if (p.status === 'applying' || p.status === 'done') {
          $('#updateProgressFill').style.width = '100%';
          $('#updateSub').textContent = 'Применяю обновление и перезапускаю BeamMNG.Mods…';
          updatePollTimer = null;
        } else if (p.status === 'error') {
          $('#updateSub').textContent = `Ошибка обновления: ${p.error}`;
          $('#btnDoUpdate').disabled = false;
          $('#btnDoUpdate').textContent = 'Повторить';
          toast(`Ошибка обновления: ${p.error}`, 'err');
          updatePollTimer = null;
        } else {
          updatePollTimer = null;
        }
      } catch {
        updatePollTimer = null;
      }
    };
    tick();
  };

  $('#btnCheckUpdates').addEventListener('click', () => checkUpdates(false));
  $('#btnDismissUpdate').addEventListener('click', () => $('#updateBanner').classList.add('hidden'));
  $('#btnDoUpdate').addEventListener('click', async () => {
    if (!pendingUpdate || !pendingUpdate.assetUrl) return;
    try {
      $('#btnDoUpdate').disabled = true;
      $('#btnDoUpdate').textContent = 'Загрузка…';
      await api('/api/update/start', {
        method: 'POST',
        body: JSON.stringify({
          assetUrl: pendingUpdate.assetUrl,
          version: pendingUpdate.latestVersion,
        }),
      });
      pollUpdateProgress();
    } catch (err) {
      $('#btnDoUpdate').disabled = false;
      $('#btnDoUpdate').textContent = 'Обновить';
      toast(err.message, 'err');
    }
  });

  // Silent background check shortly after launch
  setTimeout(() => checkUpdates(true), 2500);

  $('#btnAutodetect').addEventListener('click', async () => {
    try {
      const data = await api('/api/config/autodetect', { method: 'POST' });
      $('#cfgUserDir').value = data.config.userDir || '';
      $('#cfgGameExe').value = data.config.gameExe || '';
      $('#cfgBeammpExe').value = data.config.beammpExe || '';
      toast(data.config.userDir ? 'Пути определены!' : 'Папка BeamNG.drive не найдена автоматически', data.config.userDir ? 'ok' : 'info');
      loadInstalled();
    } catch (err) {
      toast(err.message, 'err');
    }
  });

  const doClearCache = async () => {
    if (!confirm('Очистить кэш BeamNG.drive (папка temp)?')) return;
    try {
      const res = await api('/api/cache/clear', { method: 'POST' });
      toast(`Кэш очищен (освобождено ${formatBytes(res.freedBytes)})`, 'ok');
    } catch (err) {
      toast(err.message, 'err');
    }
  };
  $('#btnClearCache').addEventListener('click', doClearCache);
  $('#btnQuickCache').addEventListener('click', doClearCache);

  $('#btnLaunch').addEventListener('click', async () => {
    try {
      await api('/api/launch', { method: 'POST', body: JSON.stringify({}) });
      toast('Запуск BeamNG.drive…', 'ok');
    } catch (err) {
      toast(err.message, 'err');
    }
  });
  $('#btnLaunchMp').addEventListener('click', async () => {
    try {
      await api('/api/launch', { method: 'POST', body: JSON.stringify({ mode: 'beammp' }) });
      toast('Запуск BeamMP…', 'ok');
    } catch (err) {
      toast(err.message, 'err');
    }
  });

  $('#modalClose').addEventListener('click', () => $('#modModal').classList.add('hidden'));
  $('#modModal').addEventListener('click', e => {
    if (e.target.id === 'modModal') $('#modModal').classList.add('hidden');
  });
}

(async function init() {
  bindEvents();
  await loadMeta();
  await Promise.all([loadCatalog(), loadInstalled(), loadProfiles(), loadDownloads()]);
})();
