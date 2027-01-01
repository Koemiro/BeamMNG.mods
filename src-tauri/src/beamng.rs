use once_cell::sync::Lazy;
use regex::Regex;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const BASE_URL: &str = "https://www.beamng.com";
const USER_AGENT: &str = "BeamMNG.Mods/0.1 (standalone desktop tool)";
const CACHE_TTL: Duration = Duration::from_secs(300);

#[derive(Debug, Clone, Serialize)]
pub struct Category {
    pub slug: &'static str,
    pub name: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct OrderOption {
    pub key: &'static str,
    pub name: &'static str,
}

pub const CATEGORIES: &[Category] = &[
    Category { slug: "", name: "Все" },
    Category { slug: "vehicles.2", name: "Транспорт" },
    Category { slug: "terrains-levels-maps.9", name: "Карты" },
    Category { slug: "scenarios.8", name: "Сценарии" },
    Category { slug: "user-interface-apps.10", name: "UI-приложения" },
    Category { slug: "sounds.13", name: "Звуки" },
    Category { slug: "skins.12", name: "Скины" },
    Category { slug: "mods-of-mods.7", name: "Моды для модов" },
    Category { slug: "license-plates.15", name: "Номера" },
    Category { slug: "automation.16", name: "Automation" },
    Category { slug: "track-builder.17", name: "Track Builder" },
];

pub const ORDERS: &[OrderOption] = &[
    OrderOption { key: "last_update", name: "Недавно обновлённые" },
    OrderOption { key: "download_count", name: "По скачиваниям" },
    OrderOption { key: "rating_weighted", name: "По рейтингу" },
    OrderOption { key: "resource_date", name: "Сначала новые" },
    OrderOption { key: "title", name: "По названию" },
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceItem {
    pub id: String,
    pub slug: String,
    pub url: String,
    pub title: String,
    pub version: String,
    pub icon: String,
    pub author: String,
    pub category: String,
    pub tagline: String,
    pub rating: f64,
    pub rating_count: String,
    pub downloads: String,
    pub subscriptions: String,
    pub updated: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceListResponse {
    pub page: usize,
    pub order: String,
    pub category: String,
    pub total_pages: usize,
    pub items: Vec<ResourceItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scanned_pages: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResourceDetail {
    pub id: String,
    pub slug: String,
    pub url: String,
    pub title: String,
    pub version: String,
    pub author: String,
    pub downloads: String,
    pub rating: f64,
    pub file_size: String,
    pub icon: String,
    pub images: Vec<String>,
    pub download_url: String,
    pub description_html: String,
}

static LIST_CACHE: Lazy<Mutex<HashMap<String, (Instant, ResourceListResponse)>>> =
    Lazy::new(|| Mutex::new(HashMap::new()));
static DETAIL_CACHE: Lazy<Mutex<HashMap<String, (Instant, ResourceDetail)>>> =
    Lazy::new(|| Mutex::new(HashMap::new()));

static RE_ITEM: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"(?s)<li class="resourceListItem.*?</li>"#).unwrap());
static RE_ID: Lazy<Regex> = Lazy::new(|| Regex::new(r#"id="resource-(\d+)""#).unwrap());
static RE_H3_TITLE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"(?s)<h3 class="title">(.*?)</h3>"#).unwrap());
static RE_MOD_LINK: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?s)<a\s+[^>]*href="(resources/[^/"?]+\.\d+/)"[^>]*>(.*?)</a>(?:\s*<span class="version">(.*?)</span>)?"#).unwrap()
});
static RE_ICON: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"class="resourceIcon"[^>]*><img[^>]+src="([^"]+)""#).unwrap());
static RE_AUTHOR: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"(?s)href="resources/authors/[^"]+"[^>]*>(.*?)</a>"#).unwrap());
static RE_CAT: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"(?s)href="resources/categories/[^"]+"[^>]*>(.*?)</a>"#).unwrap());
static RE_TAG: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"(?s)<div class="tagLine">(.*?)</div>"#).unwrap());
static RE_RATING: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"class="ratings"[^>]+title="([^"]+)""#).unwrap());
static RE_RATING_COUNT: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"(?s)<span class="Hint">(.*?)</span>"#).unwrap());
static RE_DL: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"(?i)<dt>Downloads:</dt>\s*<dd>([^<]+)</dd>"#).unwrap());
static RE_SUB: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"(?i)<dt>Subscriptions:</dt>\s*<dd>([^<]+)</dd>"#).unwrap());
static RE_UPD: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?s)class="resourceUpdated".*?<span class="DateTime"[^>]*>([^<]+)</span>"#).unwrap()
});
static RE_LAST: Lazy<Regex> = Lazy::new(|| Regex::new(r#"data-last="(\d+)""#).unwrap());
static RE_TAGS: Lazy<Regex> = Lazy::new(|| Regex::new(r#"<[^>]+>"#).unwrap());
static RE_WS: Lazy<Regex> = Lazy::new(|| Regex::new(r#"\s+"#).unwrap());
static RE_SLUG_VALID: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"(?i)^resources/[a-z0-9\-_.]+\.\d+/?$"#).unwrap());
static RE_DETAIL_TITLE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"(?is)<div class="resourceInfo">.*?<h1>(.*?)</h1>"#).unwrap());
static RE_H1: Lazy<Regex> = Lazy::new(|| Regex::new(r#"(?is)<h1[^>]*>(.*?)</h1>"#).unwrap());
static RE_DETAIL_VER: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"(?is)<h1[^>]*>.*?<span class="muted">(.*?)</span>"#).unwrap());
static RE_DL_LINK: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"href="(resources/[^"]+/download\?version=\d+)""#).unwrap());
static RE_FILE_SIZE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?i)<small class="minorText">([^<]*(?:KB|MB|GB|bytes)[^<]*)</small>"#).unwrap()
});
static RE_TOTAL_DL: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?i)Total Downloads:\s*</dt>\s*<dd[^>]*>([^<]+)</dd>"#).unwrap()
});
static RE_AVG_RATING: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"(?i)itemprop="average"[^>]*>([\d.]+)</span>"#).unwrap());
static RE_DETAIL_ICON: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"(?is)class="resourceIcon"[^>]*>.*?<img[^>]+src="([^"]+)""#).unwrap());
static RE_DESC: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<article><blockquote class="ugc baseHtml messageText">(.*?)</blockquote>"#).unwrap()
});
static RE_IMGS: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"(?i)src="(attachments/[^"]+)""#).unwrap());
static RE_BAD_TAGS: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?is)<(script|style|iframe|object|embed)[^>]*>.*?</(script|style|iframe|object|embed)>"#).unwrap()
});
static RE_ON_ATTR: Lazy<Regex> =
    Lazy::new(|| Regex::new(r#"(?i)\s+on\w+=("[^"]*"|'[^']*')"#).unwrap());
static RE_REL_ATTR: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r#"(?i)(src|href)="([^"]+)""#).unwrap()
});
static RE_ANCHOR: Lazy<Regex> = Lazy::new(|| Regex::new(r#"(?i)<a\s+"#).unwrap());

fn decode_html(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#039;", "'")
        .replace("&nbsp;", " ")
}

fn strip_tags(html: &str) -> String {
    let no_tags = RE_TAGS.replace_all(html, " ");
    let decoded = decode_html(&no_tags);
    RE_WS.replace_all(decoded.trim(), " ").to_string()
}

fn absolute_url(url: &str) -> String {
    if url.is_empty() {
        return String::new();
    }
    if url.starts_with("http://") || url.starts_with("https://") {
        url.to_string()
    } else {
        format!("{}/{}", BASE_URL, url.trim_start_matches('/'))
    }
}

fn fetch_html(url: &str) -> Result<String, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(20))
        .build();
    let res = agent
        .get(url)
        .set("User-Agent", USER_AGENT)
        .set("Accept", "text/html,application/xhtml+xml")
        .set("Accept-Language", "en-US,en;q=0.9")
        .call()
        .map_err(|e| format!("Ошибка запроса {}: {}", url, e))?;
    res.into_string()
        .map_err(|e| format!("Ошибка чтения ответа: {}", e))
}

fn parse_resource_list(html: &str) -> (Vec<ResourceItem>, usize) {
    let mut items = Vec::new();
    for m in RE_ITEM.find_iter(html) {
        let block = m.as_str();
        let id = match RE_ID.captures(block).and_then(|c| c.get(1)) {
            Some(v) => v.as_str().to_string(),
            None => continue,
        };
        let h3_inner = match RE_H3_TITLE.captures(block).and_then(|c| c.get(1)) {
            Some(v) => v.as_str(),
            None => continue,
        };
        let title_cap = match RE_MOD_LINK.captures(h3_inner) {
            Some(c) => c,
            None => continue,
        };
        let slug = title_cap.get(1).map(|m| m.as_str()).unwrap_or("").to_string();
        let title = strip_tags(title_cap.get(2).map(|m| m.as_str()).unwrap_or(""));
        let version = strip_tags(title_cap.get(3).map(|m| m.as_str()).unwrap_or(""));
        let icon = RE_ICON
            .captures(block)
            .and_then(|c| c.get(1))
            .map(|m| absolute_url(m.as_str()))
            .unwrap_or_default();
        let author = RE_AUTHOR
            .captures(block)
            .and_then(|c| c.get(1))
            .map(|m| strip_tags(m.as_str()))
            .unwrap_or_default();
        let category = RE_CAT
            .captures(block)
            .and_then(|c| c.get(1))
            .map(|m| strip_tags(m.as_str()))
            .unwrap_or_default();
        let tagline = RE_TAG
            .captures(block)
            .and_then(|c| c.get(1))
            .map(|m| strip_tags(m.as_str()))
            .unwrap_or_default();
        let rating = RE_RATING
            .captures(block)
            .and_then(|c| c.get(1))
            .and_then(|m| m.as_str().parse::<f64>().ok())
            .unwrap_or(0.0);
        let rating_count = RE_RATING_COUNT
            .captures(block)
            .and_then(|c| c.get(1))
            .map(|m| strip_tags(m.as_str()))
            .unwrap_or_default();
        let downloads = RE_DL
            .captures(block)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().trim().to_string())
            .unwrap_or_else(|| "0".to_string());
        let subscriptions = RE_SUB
            .captures(block)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().trim().to_string())
            .unwrap_or_default();
        let updated = RE_UPD
            .captures(block)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().trim().to_string())
            .unwrap_or_default();

        items.push(ResourceItem {
            id,
            url: absolute_url(&slug),
            slug,
            title,
            version,
            icon,
            author,
            category,
            tagline,
            rating,
            rating_count,
            downloads,
            subscriptions,
            updated,
        });
    }

    let total_pages = RE_LAST
        .captures(html)
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse::<usize>().ok())
        .unwrap_or_else(|| if items.is_empty() { 0 } else { 1 });

    (items, total_pages)
}

pub fn list_resources(category: &str, order: &str, page: usize) -> Result<ResourceListResponse, String> {
    let safe_page = page.max(1);
    let safe_order = if ORDERS.iter().any(|o| o.key == order) {
        order
    } else {
        "last_update"
    };
    let safe_cat = if CATEGORIES.iter().any(|c| c.slug == category) {
        category
    } else {
        ""
    };

    let url = if safe_cat.is_empty() {
        format!("{}/resources/?order={}&page={}", BASE_URL, safe_order, safe_page)
    } else {
        format!(
            "{}/resources/categories/{}/?order={}&page={}",
            BASE_URL, safe_cat, safe_order, safe_page
        )
    };

    if let Ok(guard) = LIST_CACHE.lock() {
        if let Some((ts, val)) = guard.get(&url) {
            if ts.elapsed() < CACHE_TTL {
                return Ok(val.clone());
            }
        }
    }

    let html = fetch_html(&url)?;
    let (items, total_pages) = parse_resource_list(&html);
    let resp = ResourceListResponse {
        page: safe_page,
        order: safe_order.to_string(),
        category: safe_cat.to_string(),
        total_pages,
        items,
        query: None,
        scanned_pages: None,
        note: None,
    };

    if let Ok(mut guard) = LIST_CACHE.lock() {
        if guard.len() > 100 {
            guard.clear();
        }
        guard.insert(url, (Instant::now(), resp.clone()));
    }
    Ok(resp)
}

pub fn search_resources(query: &str, category: &str, order: &str) -> Result<ResourceListResponse, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return list_resources(category, order, 1);
    }

    let terms: Vec<String> = trimmed
        .to_lowercase()
        .split_whitespace()
        .map(|s| s.to_string())
        .collect();
    let mut seen = HashSet::new();
    let mut matched = Vec::new();
    let mut scanned = 0usize;

    for p in 1..=4 {
        let page_data = list_resources(category, order, p)?;
        scanned += 1;
        for item in page_data.items {
            if !seen.insert(item.id.clone()) {
                continue;
            }
            let hay = format!(
                "{} {} {} {}",
                item.title, item.author, item.category, item.tagline
            )
            .to_lowercase();
            if terms.iter().all(|t| hay.contains(t)) {
                matched.push(item);
            }
        }
        if p >= page_data.total_pages {
            break;
        }
    }

    Ok(ResourceListResponse {
        page: 1,
        order: order.to_string(),
        category: category.to_string(),
        total_pages: 1,
        items: matched,
        query: Some(trimmed.to_string()),
        scanned_pages: Some(scanned),
        note: Some(format!(
            "Поиск выполнен по первым {} стр. категории (/search на beamng.com закрыт CrowdSec).",
            scanned
        )),
    })
}

fn sanitize_description_html(raw: &str) -> String {
    let no_bad = RE_BAD_TAGS.replace_all(raw, "");
    let no_events = RE_ON_ATTR.replace_all(&no_bad, "");
    let fixed_urls = RE_REL_ATTR.replace_all(&no_events, |caps: &regex::Captures| {
        let attr = &caps[1];
        let val = &caps[2];
        if val.starts_with("http://")
            || val.starts_with("https://")
            || val.starts_with("data:")
            || val.starts_with("mailto:")
            || val.starts_with('#')
        {
            caps[0].to_string()
        } else {
            format!("{}=\"{}\"", attr, absolute_url(val))
        }
    });
    RE_ANCHOR
        .replace_all(&fixed_urls, "<a target=\"_blank\" rel=\"noopener noreferrer\" ")
        .to_string()
}

pub fn get_resource_detail(slug_input: &str) -> Result<ResourceDetail, String> {
    let mut clean = slug_input.trim().trim_start_matches('/').to_string();
    if let Some(pos) = clean.find("resources/") {
        clean = clean[pos..].to_string();
    }
    if !RE_SLUG_VALID.is_match(&clean) {
        return Err("Некорректный идентификатор мода".to_string());
    }
    let normalized = if clean.ends_with('/') {
        clean
    } else {
        format!("{}/", clean)
    };
    let url = absolute_url(&normalized);

    if let Ok(guard) = DETAIL_CACHE.lock() {
        if let Some((ts, val)) = guard.get(&normalized) {
            if ts.elapsed() < CACHE_TTL {
                return Ok(val.clone());
            }
        }
    }

    let html = fetch_html(&url)?;

    let id = normalized
        .trim_end_matches('/')
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_string();

    let mut title = RE_DETAIL_TITLE
        .captures(&html)
        .or_else(|| RE_H1.captures(&html))
        .and_then(|c| c.get(1))
        .map(|m| strip_tags(m.as_str()))
        .unwrap_or_else(|| normalized.clone());

    let version = RE_DETAIL_VER
        .captures(&html)
        .and_then(|c| c.get(1))
        .map(|m| strip_tags(m.as_str()))
        .unwrap_or_default();

    if !version.is_empty() && title.ends_with(&version) {
        title = title[..title.len() - version.len()].trim().to_string();
    }

    let download_url = RE_DL_LINK
        .captures(&html)
        .and_then(|c| c.get(1))
        .map(|m| absolute_url(m.as_str()))
        .unwrap_or_default();

    let file_size = RE_FILE_SIZE
        .captures(&html)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim().to_string())
        .unwrap_or_default();

    let author = RE_AUTHOR
        .captures(&html)
        .and_then(|c| c.get(1))
        .map(|m| strip_tags(m.as_str()))
        .unwrap_or_default();

    let downloads = RE_TOTAL_DL
        .captures(&html)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim().to_string())
        .unwrap_or_default();

    let rating = RE_AVG_RATING
        .captures(&html)
        .and_then(|c| c.get(1))
        .and_then(|m| m.as_str().parse::<f64>().ok())
        .unwrap_or(0.0);

    let icon = RE_DETAIL_ICON
        .captures(&html)
        .and_then(|c| c.get(1))
        .map(|m| absolute_url(m.as_str()))
        .unwrap_or_else(|| {
            if let Ok(num) = id.parse::<u64>() {
                format!("{}/data/resource_icons/{}/{}.jpg", BASE_URL, num / 1000, num)
            } else {
                String::new()
            }
        });

    let description_html = RE_DESC
        .captures(&html)
        .and_then(|c| c.get(1))
        .map(|m| sanitize_description_html(m.as_str()))
        .unwrap_or_default();

    let mut images = Vec::new();
    let mut seen_imgs = HashSet::new();
    for cap in RE_IMGS.captures_iter(&html) {
        let abs = absolute_url(&cap[1]);
        if seen_imgs.insert(abs.clone()) {
            images.push(abs);
            if images.len() >= 12 {
                break;
            }
        }
    }

    let detail = ResourceDetail {
        id,
        slug: normalized.clone(),
        url,
        title,
        version,
        author,
        downloads,
        rating,
        file_size,
        icon,
        images,
        download_url,
        description_html,
    };

    if let Ok(mut guard) = DETAIL_CACHE.lock() {
        if guard.len() > 100 {
            guard.clear();
        }
        guard.insert(normalized, (Instant::now(), detail.clone()));
    }

    Ok(detail)
}

fn sanitize_filename(name: &str) -> String {
    let mut cleaned: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if (c as u32) < 32 => '_',
            _ => c,
        })
        .collect();
    cleaned = cleaned.trim().to_string();
    if cleaned.is_empty() {
        cleaned = "mod.zip".to_string();
    }
    if !cleaned.to_lowercase().ends_with(".zip") {
        cleaned.push_str(".zip");
    }
    cleaned
}

pub fn download_mod_file<F>(
    download_url: &str,
    target_dir: &Path,
    fallback_name: &str,
    mut on_progress: F,
) -> Result<(String, PathBuf, u64), String>
where
    F: FnMut(u64, u64, &str),
{
    if !download_url.starts_with("https://www.beamng.com/resources/") {
        return Err("Разрешены только прямые ссылки с beamng.com".to_string());
    }
    fs::create_dir_all(target_dir).map_err(|e| e.to_string())?;

    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(600))
        .redirects(5)
        .build();

    let res = agent
        .get(download_url)
        .set("User-Agent", USER_AGENT)
        .call()
        .map_err(|e| format!("Ошибка скачивания: {}", e))?;

    let final_url = res.get_url().to_string();
    let mut filename = String::new();
    if let Some(cd) = res.header("content-disposition") {
        if let Some(idx) = cd.to_lowercase().find("filename=") {
            let raw = cd[idx + 9..].split(';').next().unwrap_or("").trim().trim_matches('"');
            if !raw.is_empty() {
                filename = raw.to_string();
            }
        }
    }
    if filename.is_empty() {
        if let Ok(parsed) = url::Url::parse(&final_url) {
            if let Some(seg) = parsed.path_segments().and_then(|s| s.last()) {
                if seg.to_lowercase().ends_with(".zip") {
                    filename = seg.to_string();
                }
            }
        }
    }
    if filename.is_empty() {
        filename = fallback_name.to_string();
    }
    let filename = sanitize_filename(&filename);

    let total: u64 = res
        .header("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);

    let final_path = target_dir.join(&filename);
    let temp_path = target_dir.join(format!("{}.downloading", filename));

    let mut reader = res.into_reader();
    let mut file = File::create(&temp_path).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; 64 * 1024];
    let mut downloaded: u64 = 0;

    let write_res: Result<(), String> = (|| {
        loop {
            let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            downloaded += n as u64;
            on_progress(downloaded, total, &filename);
        }
        file.flush().map_err(|e| e.to_string())?;
        Ok(())
    })();

    drop(file);
    if let Err(e) = write_res {
        let _ = fs::remove_file(&temp_path);
        return Err(e);
    }

    fs::rename(&temp_path, &final_path).map_err(|e| e.to_string())?;
    Ok((filename, final_path, downloaded))
}
