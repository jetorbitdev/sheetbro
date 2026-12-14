use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

const APP_ID: &str = "com.jetorbit.spritsit";
pub const MAX_RECENT: usize = 10;

#[derive(Clone, Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct RecentFiles {
    files: Vec<String>,
}

fn store_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join(APP_ID).join("recent.json"))
}

impl RecentFiles {
    pub fn load() -> Self {
        store_path()
            .map(|p| Self::load_from(&p))
            .unwrap_or_default()
    }

    pub fn load_from(path: &Path) -> Self {
        let mut recent: Self = fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        recent.files.truncate(MAX_RECENT);
        recent
    }

    pub fn save(&self) {
        if let Some(path) = store_path() {
            let _ = self.save_to(&path);
        }
    }

    pub fn save_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let json = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        fs::write(path, json).map_err(|e| e.to_string())
    }

    pub fn entries(&self) -> &[String] {
        &self.files
    }

    /// Moves `path` to the front of the list, deduplicating and capping at `MAX_RECENT`.
    pub fn add(&mut self, path: impl Into<String>) {
        let path = path.into();
        if path.is_empty() {
            return;
        }
        let target = Path::new(&path);
        self.files.retain(|p| Path::new(p) != target);
        self.files.insert(0, path);
        self.files.truncate(MAX_RECENT);
    }

    /// Removes `path` from the list. Returns `true` if it was present.
    pub fn remove(&mut self, path: &str) -> bool {
        let target = Path::new(path);
        let before = self.files.len();
        self.files.retain(|p| Path::new(p) != target);
        self.files.len() != before
    }

    pub fn clear(&mut self) {
        self.files.clear();
    }
}

/// Builds readable menu labels for each path: just the filename when unique,
/// `filename — parent` when two entries share a filename, and a `~`-shortened
/// full path if even the parent folder name collides.
pub fn display_labels(paths: &[String]) -> Vec<String> {
    let home = dirs::home_dir();
    let names: Vec<String> = paths
        .iter()
        .map(|p| {
            Path::new(p)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| p.clone())
        })
        .collect();

    let mut name_counts: HashMap<&str, usize> = HashMap::new();
    for name in &names {
        *name_counts.entry(name.as_str()).or_insert(0) += 1;
    }

    let with_parent: Vec<String> = paths
        .iter()
        .zip(&names)
        .map(|(p, name)| {
            if name_counts[name.as_str()] <= 1 {
                return name.clone();
            }
            match Path::new(p).parent().and_then(|d| d.file_name()) {
                Some(parent) => format!("{name} — {}", parent.to_string_lossy()),
                None => shorten_home(p, home.as_deref()),
            }
        })
        .collect();

    let mut label_counts: HashMap<&str, usize> = HashMap::new();
    for label in &with_parent {
        *label_counts.entry(label.as_str()).or_insert(0) += 1;
    }

    paths
        .iter()
        .zip(&with_parent)
        .map(|(p, label)| {
            if label_counts[label.as_str()] <= 1 {
                label.clone()
            } else {
                shorten_home(p, home.as_deref())
            }
        })
        .collect()
}

fn shorten_home(path: &str, home: Option<&Path>) -> String {
    if let Some(home) = home {
        if let Ok(rest) = Path::new(path).strip_prefix(home) {
            return format!("~/{}", rest.display());
        }
    }
    path.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("spritsit-recent-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    #[test]
    fn add_deduplicates_orders_most_recent_first_and_caps() {
        let mut r = RecentFiles::default();
        for i in 0..12 {
            r.add(format!("/tmp/file-{i}.xlsx"));
        }
        assert_eq!(r.entries().len(), MAX_RECENT);
        assert_eq!(r.entries()[0], "/tmp/file-11.xlsx");
        assert_eq!(r.entries()[9], "/tmp/file-2.xlsx");

        // Re-adding an existing entry moves it to the top without growing the list.
        r.add("/tmp/file-5.xlsx");
        assert_eq!(r.entries().len(), MAX_RECENT);
        assert_eq!(r.entries()[0], "/tmp/file-5.xlsx");
        assert_eq!(r.entries().iter().filter(|p| *p == "/tmp/file-5.xlsx").count(), 1);
    }

    #[test]
    fn remove_and_clear() {
        let mut r = RecentFiles::default();
        r.add("/tmp/a.xlsx");
        r.add("/tmp/b.xlsx");
        assert!(r.remove("/tmp/a.xlsx"));
        assert!(!r.remove("/tmp/missing.xlsx"));
        assert_eq!(r.entries(), &["/tmp/b.xlsx"]);
        r.clear();
        assert!(r.entries().is_empty());
    }

    #[test]
    fn save_and_load_roundtrip() {
        let path = tmp("recent.json");
        let mut r = RecentFiles::default();
        r.add("/tmp/first.xlsx");
        r.add("/tmp/second.csv");
        r.save_to(&path).unwrap();

        let loaded = RecentFiles::load_from(&path);
        assert_eq!(loaded, r);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn load_missing_or_corrupt_returns_empty() {
        let missing = tmp("does-not-exist.json");
        let _ = fs::remove_file(&missing);
        assert!(RecentFiles::load_from(&missing).entries().is_empty());

        let corrupt = tmp("corrupt.json");
        fs::write(&corrupt, "{not valid json").unwrap();
        assert!(RecentFiles::load_from(&corrupt).entries().is_empty());
        let _ = fs::remove_file(corrupt);
    }

    #[test]
    fn display_labels_disambiguate_collisions() {
        let paths = vec![
            "/work/alpha/budget.xlsx".to_string(),
            "/work/beta/budget.xlsx".to_string(),
            "/work/notes.csv".to_string(),
        ];
        assert_eq!(
            display_labels(&paths),
            vec!["budget.xlsx — alpha", "budget.xlsx — beta", "notes.csv"]
        );

        // Same filename and same parent folder name fall back to full path.
        let deep = vec![
            "/a/reports/q1.xlsx".to_string(),
            "/b/reports/q1.xlsx".to_string(),
        ];
        assert_eq!(display_labels(&deep), vec!["/a/reports/q1.xlsx", "/b/reports/q1.xlsx"]);
    }
}
