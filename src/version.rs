//! What made a video: the release, the commit and the look version, plus
//! fingerprints of the inputs. `library` compares these with the current ones
//! to find videos that are out of date.

use std::path::Path;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// Bump when a render of the same replay with the same preset would look or
/// sound different (HUD, gameplay drawing, audio mix, cuts). Not for refactors,
/// CLI or docs changes: a bump marks every existing video as stale.
pub const LOOK: u32 = 1;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const COMMIT: &str = env!("OSR_GIT_COMMIT");

/// `0.2.0 (abc1234)` for `--version`.
pub const LONG: &str = concat!(env!("CARGO_PKG_VERSION"), " (", env!("OSR_GIT_COMMIT"), ")");

/// `version`, `commit` and `look` for a sidecar or post.json.
pub fn build() -> Value {
    json!({ "version": VERSION, "commit": COMMIT, "look": LOOK })
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// First 16 hex chars of SHA-256: plenty to tell inputs apart.
pub fn short_hash(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes)[..8])
}

/// Hash of a value's JSON (serde_json sorts object keys, so it is stable).
pub fn value_hash(v: &impl serde::Serialize) -> String {
    short_hash(&serde_json::to_vec(v).unwrap_or_default())
}

pub fn file_hash(path: &Path) -> Option<String> {
    std::fs::read(path).ok().map(|b| short_hash(&b))
}

/// A skin folder's fingerprint from its files' names, sizes and mtimes:
/// cheap (no reading) and changes when a file is added, removed or edited.
pub fn dir_hash(dir: &Path) -> Option<String> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            let path = e.path();
            let Ok(meta) = e.metadata() else { continue };
            if meta.is_dir() {
                walk(&path, root, out);
            } else {
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_secs());
                let rel = path.strip_prefix(root).unwrap_or(&path);
                out.push(format!("{}\t{}\t{mtime}", rel.display(), meta.len()));
            }
        }
    }
    if !dir.is_dir() {
        return None;
    }
    let mut files = Vec::new();
    walk(dir, dir, &mut files);
    files.sort();
    Some(short_hash(files.join("\n").as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_are_stable_and_short() {
        assert_eq!(short_hash(b"abc"), "ba7816bf8f01cfea");
        let a = json!({ "b": 1, "a": [1, 2] });
        let b = json!({ "a": [1, 2], "b": 1 });
        assert_eq!(value_hash(&a), value_hash(&b));
        assert_ne!(value_hash(&a), value_hash(&json!({ "a": [2, 1], "b": 1 })));
    }

    #[test]
    fn dir_hash_sees_new_files() {
        let dir = std::env::temp_dir().join(format!("osr-dirhash-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a.png"), b"x").unwrap();
        let before = dir_hash(&dir).unwrap();
        assert_eq!(dir_hash(&dir).unwrap(), before);
        std::fs::write(dir.join("sub/b.wav"), b"yy").unwrap();
        assert_ne!(dir_hash(&dir).unwrap(), before);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(dir_hash(&dir).is_none());
    }
}
