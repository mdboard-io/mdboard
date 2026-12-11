//! External board cache.
//!
//! A versioned snapshot of card metadata and event headers, kept outside the
//! project's `.mdboard/` directory and validated by a fingerprint of the board
//! files (relative path, mtime and size). A missing, corrupt or stale cache is
//! a miss; the caller falls back to a full scan and rewrites it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use mdboard_core::process::{Event, ProcessCard};

/// Bump when the snapshot layout changes; old caches then read as a miss.
pub const CACHE_VERSION: u32 = 1;

const CACHE_FILE: &str = "board-cache.json";

/// Identity of one board file used to validate a snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileStamp {
    pub path: String,
    pub mtime_nanos: i128,
    pub len: u64,
}

/// The persisted card metadata and event headers for one board.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoardCache {
    pub schema: u32,
    pub fingerprint: Vec<FileStamp>,
    pub cards: Vec<ProcessCard>,
    pub events: Vec<Event>,
    /// Card id to board-relative path, so a hit can rebuild `card_paths`.
    pub card_paths: BTreeMap<String, String>,
}

impl BoardCache {
    #[must_use]
    pub fn new(
        fingerprint: Vec<FileStamp>,
        cards: Vec<ProcessCard>,
        events: Vec<Event>,
        card_paths: BTreeMap<String, String>,
    ) -> Self {
        Self {
            schema: CACHE_VERSION,
            fingerprint,
            cards,
            events,
            card_paths,
        }
    }

    /// True when this snapshot matches the current board files.
    #[must_use]
    pub fn is_current(&self, fingerprint: &[FileStamp]) -> bool {
        self.schema == CACHE_VERSION && self.fingerprint == *fingerprint
    }

    /// Read a snapshot. A missing or corrupt file is `None`, never an error.
    pub fn read(path: &Path) -> Result<Option<Self>> {
        if !path.is_file() {
            return Ok(None);
        }
        let bytes = std::fs::read(path)?;
        Ok(serde_json::from_slice(&bytes).ok())
    }

    /// Write the snapshot atomically so a crash cannot leave a half file.
    pub fn write(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("cannot create {}", parent.display()))?;
        }
        let temporary = path.with_extension("json.tmp");
        let bytes = serde_json::to_vec(self).context("cannot serialize the board cache")?;
        std::fs::write(&temporary, bytes)
            .with_context(|| format!("cannot write {}", temporary.display()))?;
        std::fs::rename(&temporary, path)
            .with_context(|| format!("cannot replace {}", path.display()))?;
        Ok(())
    }
}

/// Fingerprint every file in `directories`, relative to `root`, in stable order.
/// The stat walk is parallelized: it dominates a warm read on large boards.
pub fn fingerprint(root: &Path, directories: &[PathBuf]) -> Result<Vec<FileStamp>> {
    let mut paths = Vec::new();
    for directory in directories {
        let Ok(entries) = std::fs::read_dir(directory) else {
            continue;
        };
        for entry in entries.flatten() {
            paths.push(entry.path());
        }
    }
    let threads = std::thread::available_parallelism()
        .map_or(4, |count| count.get().min(16))
        .max(1);
    let chunk = paths.len().div_ceil(threads).max(1);
    let mut stamps = Vec::with_capacity(paths.len());
    std::thread::scope(|scope| {
        let handles = paths
            .chunks(chunk)
            .map(|slice| {
                scope.spawn(move || {
                    slice
                        .iter()
                        .filter_map(|path| stamp_file(root, path))
                        .collect::<Vec<_>>()
                })
            })
            .collect::<Vec<_>>();
        for handle in handles {
            if let Ok(values) = handle.join() {
                stamps.extend(values);
            }
        }
    });
    stamps.sort_by(|left, right| left.path.cmp(&right.path));
    Ok(stamps)
}

fn stamp_file(root: &Path, path: &Path) -> Option<FileStamp> {
    let metadata = std::fs::metadata(path).ok()?;
    if !metadata.is_file() {
        return None;
    }
    let age = metadata
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?;
    Some(FileStamp {
        path: path
            .strip_prefix(root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/"),
        mtime_nanos: i128::try_from(age.as_nanos()).unwrap_or(i128::MAX),
        len: metadata.len(),
    })
}

/// Where the cache for `root` lives: an external cache directory, never inside
/// the project. `MDBOARD_CACHE_DIR` overrides the base (useful for tests).
#[must_use]
pub fn cache_path(root: &Path) -> PathBuf {
    cache_dir(root).join(CACHE_FILE)
}

/// A small, separately invalidated cache for the rendered `brief` output.
#[must_use]
pub fn brief_cache_path(root: &Path) -> PathBuf {
    cache_dir(root).join("brief-cache.json")
}

fn cache_dir(root: &Path) -> PathBuf {
    let base = std::env::var_os("MDBOARD_CACHE_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from))
        .or_else(|| {
            std::env::var_os("HOME").map(|home| {
                if cfg!(target_os = "macos") {
                    PathBuf::from(home).join("Library/Caches")
                } else {
                    PathBuf::from(home).join(".cache")
                }
            })
        })
        .unwrap_or_else(std::env::temp_dir);
    base.join("mdboard").join(board_key(root))
}

fn generation_path(root: &Path) -> PathBuf {
    cache_dir(root).join("generation")
}

/// The board write generation. It advances on every mutation made through
/// `ProcessLoaded`, so a generation-keyed read cache can skip the stat walk.
#[must_use]
pub fn generation(root: &Path) -> u64 {
    std::fs::read_to_string(generation_path(root))
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .unwrap_or(0)
}

/// Advance the write generation after a mutation.
pub fn bump_generation(root: &Path) {
    let path = generation_path(root);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let next = generation(root).wrapping_add(1);
    let _ = std::fs::write(path, next.to_string());
}

/// Stable, collision-resistant key for a board root.
fn board_key(root: &Path) -> String {
    use sha2::{Digest, Sha256};
    let canonical = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let digest = Sha256::digest(canonical.to_string_lossy().as_bytes());
    digest
        .iter()
        .take(12)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdboard_core::process::Kind;

    fn card(id: &str) -> ProcessCard {
        ProcessCard::new_intent(
            Kind::Proposal,
            id.to_owned(),
            "Cached card",
            "owner",
            "2026-01-01T00:00:00Z".to_owned(),
        )
    }

    #[test]
    fn a_cache_round_trips_and_detects_staleness() {
        let dir = tempfile::TempDir::new().unwrap();
        let cards = dir.path().join("cards");
        std::fs::create_dir_all(&cards).unwrap();
        std::fs::write(cards.join("0001.md"), "one").unwrap();
        let stamp = fingerprint(dir.path(), std::slice::from_ref(&cards)).unwrap();
        let cache = BoardCache::new(
            stamp.clone(),
            vec![card("#0001")],
            Vec::new(),
            BTreeMap::from([("#0001".to_owned(), "cards/0001.md".to_owned())]),
        );
        let path = dir.path().join("cache.json");
        cache.write(&path).unwrap();
        let loaded = BoardCache::read(&path).unwrap().unwrap();
        assert!(loaded.is_current(&stamp));
        assert_eq!(loaded.cards.len(), 1);
        assert_eq!(loaded.card_paths.len(), 1);

        std::fs::write(cards.join("0001.md"), "changed").unwrap();
        let changed = fingerprint(dir.path(), &[cards]).unwrap();
        assert!(!loaded.is_current(&changed));
    }

    #[test]
    fn a_corrupt_cache_is_a_miss() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("cache.json");
        std::fs::write(&path, "not json").unwrap();
        assert!(BoardCache::read(&path).unwrap().is_none());
    }

    #[test]
    fn the_cache_path_stays_outside_the_board() {
        let root = Path::new("/tmp/example-board");
        assert!(!cache_path(root).starts_with(root));
    }
}
