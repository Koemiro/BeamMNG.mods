use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::path::Path;
use zip::ZipArchive;

#[derive(Debug, Clone, Serialize)]
pub struct ConflictEntry {
    pub path: String,
    pub mods: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictPair {
    pub mod_a: String,
    pub mod_b: String,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScanError {
    pub filename: String,
    pub error: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictReport {
    pub configured: bool,
    pub scanned_mods: usize,
    pub total_conflicts: usize,
    pub pairs: Vec<ConflictPair>,
    pub conflicts: Vec<ConflictEntry>,
    pub errors: Vec<ScanError>,
}

fn is_ignored_entry(entry_path: &str) -> bool {
    let lower = entry_path.to_lowercase();
    if lower.starts_with("mod_info/") || lower.starts_with("__macosx/") {
        return true;
    }
    let base = lower.rsplit('/').next().unwrap_or(&lower);
    matches!(
        base,
        "mod_info.json"
            | "info.json"
            | "readme.txt"
            | "readme.md"
            | "license.txt"
            | "license"
            | "credits.txt"
            | "thumbs.db"
            | "desktop.ini"
            | ".ds_store"
    )
}

pub fn scan_conflicts(mods: &[(String, std::path::PathBuf)]) -> ConflictReport {
    let mut path_map: HashMap<String, ConflictEntry> = HashMap::new();
    let mut errors: Vec<ScanError> = Vec::new();

    for (filename, full_path) in mods {
        let file = match File::open(full_path) {
            Ok(f) => f,
            Err(e) => {
                errors.push(ScanError {
                    filename: filename.clone(),
                    error: e.to_string(),
                });
                continue;
            }
        };

        let archive = match ZipArchive::new(file) {
            Ok(a) => a,
            Err(e) => {
                errors.push(ScanError {
                    filename: filename.clone(),
                    error: e.to_string(),
                });
                continue;
            }
        };

        let mut seen_in_mod: HashSet<String> = HashSet::new();
        for i in 0..archive.len() {
            let name = match archive.name_for_index(i) {
                Some(n) => n.replace('\\', "/"),
                None => continue,
            };
            if name.is_empty() || name.ends_with('/') || is_ignored_entry(&name) {
                continue;
            }
            let key = name.to_lowercase();
            if !seen_in_mod.insert(key.clone()) {
                continue;
            }
            let entry = path_map.entry(key).or_insert_with(|| ConflictEntry {
                path: name,
                mods: Vec::new(),
            });
            entry.mods.push(filename.clone());
        }
    }

    let mut conflicts: Vec<ConflictEntry> = Vec::new();
    let mut pair_counts: HashMap<(String, String), usize> = HashMap::new();

    for item in path_map.into_values() {
        if item.mods.len() > 1 {
            let mut sorted = item.mods.clone();
            sorted.sort();
            for i in 0..sorted.len() {
                for j in (i + 1)..sorted.len() {
                    let key = (sorted[i].clone(), sorted[j].clone());
                    *pair_counts.entry(key).or_insert(0) += 1;
                }
            }
            conflicts.push(item);
        }
    }

    conflicts.sort_by(|a, b| b.mods.len().cmp(&a.mods.len()).then_with(|| a.path.cmp(&b.path)));
    let total_conflicts = conflicts.len();
    conflicts.truncate(500);

    let mut pairs: Vec<ConflictPair> = pair_counts
        .into_iter()
        .map(|((mod_a, mod_b), count)| ConflictPair { mod_a, mod_b, count })
        .collect();
    pairs.sort_by(|a, b| b.count.cmp(&a.count));

    let _ = Path::new("");
    ConflictReport {
        configured: true,
        scanned_mods: mods.len(),
        total_conflicts,
        pairs,
        conflicts,
        errors,
    }
}
