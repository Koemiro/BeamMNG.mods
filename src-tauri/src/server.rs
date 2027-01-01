use crate::beamng::{self, CATEGORIES, ORDERS};
use crate::mod_manager::{self, ModMeta};
use crate::updater;
use once_cell::sync::Lazy;
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};
use url::Url;

const INDEX_HTML: &[u8] = include_bytes!("../../public/index.html");
const STYLES_CSS: &[u8] = include_bytes!("../../public/styles.css");
const APP_JS: &[u8] = include_bytes!("../../public/app.js");
const LOGO_PNG: &[u8] = include_bytes!("../../public/logo.png");

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DownloadJob {
    id: String,
    resource_id: String,
    slug: String,
    title: String,
    icon: String,
    version: String,
    status: String,
    downloaded: u64,
    total: u64,
    filename: String,
    error: String,
    started_at: u128,
}

static DOWNLOADS: Lazy<Mutex<HashMap<String, DownloadJob>>> =
    Lazy::new(|| Mutex::new(HashMap::new()));

fn json_response(status: u16, body: String) -> Response<std::io::Cursor<Vec<u8>>> {
    let header = Header::from_bytes(&b"Content-Type"[..], &b"application/json; charset=utf-8"[..]).unwrap();
    let cache = Header::from_bytes(&b"Cache-Control"[..], &b"no-store"[..]).unwrap();
    Response::from_string(body)
        .with_status_code(StatusCode(status))
        .with_header(header)
        .with_header(cache)
}

fn send_json<T: Serialize>(req: Request, status: u16, value: &T) {
    let body = serde_json::to_string(value).unwrap_or_else(|_| "{}".to_string());
    let _ = req.respond(json_response(status, body));
}

fn send_error(req: Request, status: u16, msg: impl Into<String>) {
    send_json(req, status, &serde_json::json!({ "error": msg.into() }));
}

fn read_json_body(req: &mut Request) -> serde_json::Value {
    let mut buf = String::new();
    let _ = req.as_reader().read_to_string(&mut buf);
    if buf.trim().is_empty() {
        return serde_json::json!({});
    }
    serde_json::from_str(&buf).unwrap_or_else(|_| serde_json::json!({}))
}

fn serve_bytes(req: Request, content_type: &str, bytes: &'static [u8]) {
    let header = Header::from_bytes(&b"Content-Type"[..], content_type.as_bytes()).unwrap();
    let resp = Response::from_data(bytes.to_vec()).with_header(header);
    let _ = req.respond(resp);
}

fn start_install_job(slug: &str) -> Result<DownloadJob, String> {
    let paths = mod_manager::get_paths();
    if !paths.configured {
        return Err("Сначала укажите папку BeamNG.drive в разделе «Настройки».".to_string());
    }
    let detail = beamng::get_resource_detail(slug)?;
    if detail.download_url.is_empty() {
        return Err("У этого мода нет прямой ссылки на скачивание .zip".to_string());
    }

    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let job_id = format!("job_{}_{}", detail.id, ts);
    let job = DownloadJob {
        id: job_id.clone(),
        resource_id: detail.id.clone(),
        slug: detail.slug.clone(),
        title: detail.title.clone(),
        icon: detail.icon.clone(),
        version: detail.version.clone(),
        status: "downloading".to_string(),
        downloaded: 0,
        total: 0,
        filename: String::new(),
        error: String::new(),
        started_at: ts,
    };

    if let Ok(mut guard) = DOWNLOADS.lock() {
        guard.insert(job_id.clone(), job.clone());
    }

    let target_dir = Path::new(&paths.mods_dir).to_path_buf();
    let download_url = detail.download_url.clone();
    let fallback_name = format!("{}.zip", detail.id);
    let meta = ModMeta {
        title: detail.title.clone(),
        version: detail.version.clone(),
        author: detail.author.clone(),
        source_url: detail.url.clone(),
        icon: detail.icon.clone(),
        resource_id: detail.id.clone(),
    };

    thread::spawn(move || {
        let jid = job_id.clone();
        let res = beamng::download_mod_file(&download_url, &target_dir, &fallback_name, |dl, total, fname| {
            if let Ok(mut guard) = DOWNLOADS.lock() {
                if let Some(j) = guard.get_mut(&jid) {
                    j.downloaded = dl;
                    j.total = total;
                    j.filename = fname.to_string();
                }
            }
        });

        match res {
            Ok((filename, _full_path, size)) => {
                mod_manager::register_installed_mod(&filename, meta);
                if let Ok(mut guard) = DOWNLOADS.lock() {
                    if let Some(j) = guard.get_mut(&job_id) {
                        j.status = "done".to_string();
                        j.filename = filename;
                        j.downloaded = size;
                        j.total = size;
                    }
                }
            }
            Err(err) => {
                if let Ok(mut guard) = DOWNLOADS.lock() {
                    if let Some(j) = guard.get_mut(&job_id) {
                        j.status = "error".to_string();
                        j.error = err;
                    }
                }
            }
        }
    });

    Ok(job)
}

fn handle_request(mut req: Request) {
    let raw_url = format!("http://127.0.0.1{}", req.url());
    let parsed = match Url::parse(&raw_url) {
        Ok(u) => u,
        Err(_) => {
            send_error(req, 400, "Bad URL");
            return;
        }
    };
    let path = parsed.path().to_string();
    let method = req.method().clone();
    let query: HashMap<String, String> = parsed.query_pairs().into_owned().collect();

    if !path.starts_with("/api/") {
        match path.as_str() {
            "/" | "/index.html" => serve_bytes(req, "text/html; charset=utf-8", INDEX_HTML),
            "/styles.css" => serve_bytes(req, "text/css; charset=utf-8", STYLES_CSS),
            "/app.js" => serve_bytes(req, "application/javascript; charset=utf-8", APP_JS),
            "/logo.png" => serve_bytes(req, "image/png", LOGO_PNG),
            _ => send_error(req, 404, "Not found"),
        }
        return;
    }

    match (method, path.as_str()) {
        (Method::Get, "/api/meta") => send_json(
            req,
            200,
            &serde_json::json!({
                "categories": CATEGORIES,
                "orders": ORDERS,
                "config": mod_manager::get_config(),
                "paths": mod_manager::get_paths(),
            }),
        ),
        (Method::Post, "/api/config") => {
            let body = read_json_body(&mut req);
            let cfg = mod_manager::save_config_patch(body);
            send_json(req, 200, &serde_json::json!({ "config": cfg, "paths": mod_manager::get_paths() }));
        }
        (Method::Post, "/api/config/autodetect") => {
            let cfg = mod_manager::save_config_patch(serde_json::json!({
                "userDir": mod_manager::detect_beamng_user_dir(),
                "gameExe": mod_manager::detect_beamng_exe(),
                "beammpExe": mod_manager::detect_beammp_exe(),
            }));
            send_json(req, 200, &serde_json::json!({ "config": cfg, "paths": mod_manager::get_paths() }));
        }
        (Method::Get, "/api/catalog") => {
            let q = query.get("q").map(|s| s.as_str()).unwrap_or("");
            let cat = query.get("category").map(|s| s.as_str()).unwrap_or("");
            let order = query.get("order").map(|s| s.as_str()).unwrap_or("last_update");
            let page: usize = query.get("page").and_then(|s| s.parse().ok()).unwrap_or(1);
            let res = if !q.trim().is_empty() {
                beamng::search_resources(q, cat, order)
            } else {
                beamng::list_resources(cat, order, page)
            };
            match res {
                Ok(data) => send_json(req, 200, &data),
                Err(err) => send_error(req, 400, err),
            }
        }
        (Method::Get, "/api/catalog/detail") => {
            let slug = query.get("slug").map(|s| s.as_str()).unwrap_or("");
            match beamng::get_resource_detail(slug) {
                Ok(detail) => send_json(req, 200, &detail),
                Err(err) => send_error(req, 400, err),
            }
        }
        (Method::Post, "/api/install") => {
            let body = read_json_body(&mut req);
            let slug = body.get("slug").and_then(|v| v.as_str()).unwrap_or("");
            match start_install_job(slug) {
                Ok(job) => send_json(req, 202, &job),
                Err(err) => send_error(req, 400, err),
            }
        }
        (Method::Get, "/api/downloads") => {
            let mut list: Vec<DownloadJob> = DOWNLOADS
                .lock()
                .map(|g| g.values().cloned().collect())
                .unwrap_or_default();
            list.sort_by(|a, b| b.started_at.cmp(&a.started_at));
            list.truncate(20);
            send_json(req, 200, &serde_json::json!({ "downloads": list }));
        }
        (Method::Get, "/api/installed") => send_json(req, 200, &mod_manager::list_installed_mods()),
        (Method::Post, "/api/installed/toggle") => {
            let body = read_json_body(&mut req);
            let filename = body.get("filename").and_then(|v| v.as_str()).unwrap_or("");
            let enabled = body.get("enabled").and_then(|v| v.as_bool()).unwrap_or(true);
            match mod_manager::toggle_mod(filename, enabled) {
                Ok(v) => send_json(req, 200, &v),
                Err(e) => send_error(req, 400, e),
            }
        }
        (Method::Post, "/api/installed/delete") => {
            let body = read_json_body(&mut req);
            let filename = body.get("filename").and_then(|v| v.as_str()).unwrap_or("");
            match mod_manager::delete_mod(filename) {
                Ok(v) => send_json(req, 200, &v),
                Err(e) => send_error(req, 400, e),
            }
        }
        (Method::Post, "/api/installed/check-updates") => {
            send_json(req, 200, &mod_manager::check_installed_mod_updates());
        }
        (Method::Get, "/api/profiles") => send_json(req, 200, &mod_manager::list_profiles()),
        (Method::Post, "/api/profiles") => {
            let body = read_json_body(&mut req);
            let name = body.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let copy_current = body.get("copyCurrent").and_then(|v| v.as_bool()).unwrap_or(true);
            match mod_manager::create_profile(name, copy_current) {
                Ok(p) => send_json(req, 201, &p),
                Err(e) => send_error(req, 400, e),
            }
        }
        (Method::Post, "/api/profiles/activate") => {
            let body = read_json_body(&mut req);
            let id = body.get("id").and_then(|v| v.as_str()).unwrap_or("");
            match mod_manager::activate_profile(id) {
                Ok(v) => send_json(req, 200, &v),
                Err(e) => send_error(req, 400, e),
            }
        }
        (Method::Post, "/api/profiles/delete") => {
            let body = read_json_body(&mut req);
            let id = body.get("id").and_then(|v| v.as_str()).unwrap_or("");
            match mod_manager::delete_profile(id) {
                Ok(v) => send_json(req, 200, &v),
                Err(e) => send_error(req, 400, e),
            }
        }
        (Method::Post, "/api/conflicts/scan") => send_json(req, 200, &mod_manager::check_conflicts()),
        (Method::Post, "/api/cache/clear") => match mod_manager::clear_cache() {
            Ok(v) => send_json(req, 200, &v),
            Err(e) => send_error(req, 400, e),
        },
        (Method::Post, "/api/open-folder") => {
            let body = read_json_body(&mut req);
            let target = body.get("target").and_then(|v| v.as_str()).unwrap_or("mods");
            match mod_manager::open_folder(target) {
                Ok(v) => send_json(req, 200, &v),
                Err(e) => send_error(req, 400, e),
            }
        }
        (Method::Post, "/api/dialog/pick-folder") => {
            let body = read_json_body(&mut req);
            let title = body.get("title").and_then(|v| v.as_str()).unwrap_or("Выберите папку");
            let selected = mod_manager::pick_folder(title);
            send_json(req, 200, &serde_json::json!({ "path": selected }));
        }
        (Method::Post, "/api/dialog/pick-exe") => {
            let body = read_json_body(&mut req);
            let title = body.get("title").and_then(|v| v.as_str()).unwrap_or("Выберите исполняемый файл");
            let selected = mod_manager::pick_exe(title);
            send_json(req, 200, &serde_json::json!({ "path": selected }));
        }
        (Method::Post, "/api/window/minimize") => {
            if let Some(win) = crate::get_main_window() {
                let _ = win.minimize();
            }
            send_json(req, 200, &serde_json::json!({ "ok": true }));
        }
        (Method::Post, "/api/window/toggle-maximize") => {
            if let Some(win) = crate::get_main_window() {
                if win.is_maximized().unwrap_or(false) {
                    let _ = win.unmaximize();
                } else {
                    let _ = win.maximize();
                }
            }
            send_json(req, 200, &serde_json::json!({ "ok": true }));
        }
        (Method::Post, "/api/window/close") => {
            if let Some(win) = crate::get_main_window() {
                let _ = win.close();
            }
            send_json(req, 200, &serde_json::json!({ "ok": true }));
        }
        (Method::Post, "/api/window/drag") => {
            if let Some(win) = crate::get_main_window() {
                let _ = win.start_dragging();
            }
            send_json(req, 200, &serde_json::json!({ "ok": true }));
        }
        (Method::Post, "/api/open-github") => {
            mod_manager::open_github();
            send_json(req, 200, &serde_json::json!({ "ok": true }));
        }
        (Method::Get, "/api/update/check") => match updater::check_for_updates() {
            Ok(info) => send_json(req, 200, &info),
            Err(e) => send_error(req, 400, e),
        },
        (Method::Post, "/api/update/start") => {
            let body = read_json_body(&mut req);
            let url = body.get("assetUrl").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let ver = body.get("version").and_then(|v| v.as_str()).unwrap_or("").to_string();
            match updater::start_self_update(url, ver) {
                Ok(p) => send_json(req, 202, &p),
                Err(e) => send_error(req, 400, e),
            }
        }
        (Method::Get, "/api/update/progress") => send_json(req, 200, &updater::get_progress()),
        (Method::Post, "/api/launch") => {
            let body = read_json_body(&mut req);
            let mode = body.get("mode").and_then(|v| v.as_str());
            match mod_manager::launch_game(mode) {
                Ok(v) => send_json(req, 200, &v),
                Err(e) => send_error(req, 400, e),
            }
        }
        _ => send_error(req, 404, "Not found"),
    }
}

pub fn start_embedded_server() -> u16 {
    let server = Server::http("127.0.0.1:0").expect("Failed to bind local server");
    let port = server.server_addr().to_ip().expect("IP addr").port();

    thread::spawn(move || {
        for req in server.incoming_requests() {
            thread::spawn(move || handle_request(req));
        }
    });

    port
}
