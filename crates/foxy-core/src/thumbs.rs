use crate::decode::decode_path;
use crate::pixels::Pixels;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub struct ThumbnailCache {
    memory: Mutex<HashMap<String, Pixels>>,
    disk_dir: PathBuf,
}

impl ThumbnailCache {
    pub fn new(disk_dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&disk_dir);
        Self {
            memory: Mutex::new(HashMap::new()),
            disk_dir,
        }
    }

    pub fn clear_memory(&self) {
        if let Ok(mut memory) = self.memory.lock() {
            memory.clear();
        }
    }

    pub fn get(&self, path: &Path, edge: u32) -> Option<Pixels> {
        let key = cache_key(path, edge);
        if let Some(hit) = self.memory.lock().ok()?.get(&key).cloned() {
            return Some(hit);
        }
        let disk = self.disk_dir.join(format!("{key}.png"));
        if disk.exists() {
            if let Ok(doc) = decode_path(&disk, None) {
                let _ = self.memory.lock().map(|mut m| m.insert(key, doc.pixels.clone()));
                return Some(doc.pixels);
            }
        }
        // Many RAW files are TIFF inside, and libvips would show their unprocessed sensor data.
        let ext = path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
        let quick = if crate::decode::is_raw_ext(&ext) { None } else { crate::vips::decode_vips(path, Some(edge)).ok() };
        let thumb = if let Some(pixels) = quick {
            let orientation = crate::meta::read_metadata(path).orientation;
            let upright = if orientation != 1 {
                pixels.apply_orientation(orientation)
            } else {
                pixels
            };
            upright.resized_max(edge)
        } else {
            decode_path(path, Some(edge)).ok()?.pixels.resized_max(edge)
        };
        let _ = thumb.to_rgba_image().save(&disk);
        let _ = self.memory.lock().map(|mut m| m.insert(key, thumb.clone()));
        Some(thumb)
    }
}

fn cache_key(path: &Path, edge: u32) -> String {
    let meta = std::fs::metadata(path).ok();
    let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
    let modified = meta
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{:x}-{size}-{modified}-{edge}", hash_path(path))
}

fn hash_path(path: &Path) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    path.to_string_lossy().to_lowercase().hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_memory_drops_the_cached_thumb() {
        let dir = tempfile::tempdir().unwrap();
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/format_sample.png");
        let cache = ThumbnailCache::new(dir.path().into());
        assert!(cache.get(&path, 32).is_some());
        assert!(!cache.memory.lock().unwrap().is_empty());
        cache.clear_memory();
        assert!(cache.memory.lock().unwrap().is_empty());
        assert!(cache.get(&path, 32).is_some());
    }
}
