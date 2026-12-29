use crate::decode::is_image_ext;
use crate::natural::natural_compare;
use std::path::{Path, PathBuf};

pub fn scan_folder(file: &Path) -> Vec<PathBuf> {
    let dir = if file.is_dir() {
        file.to_path_buf()
    } else {
        file.parent().unwrap_or(file).to_path_buf()
    };
    let mut files = Vec::new();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return files;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if is_image_ext(&ext) {
            files.push(path);
        }
    }
    files.sort_by(|a, b| {
        natural_compare(
            &a.file_name().unwrap_or_default().to_string_lossy(),
            &b.file_name().unwrap_or_default().to_string_lossy(),
        )
    });
    files
}

pub fn index_of(files: &[PathBuf], path: &Path) -> Option<usize> {
    let key = path_key(path);
    files.iter().position(|p| path_key(p) == key)
}

fn path_key(path: &Path) -> String {
    let cleaned = path.to_string_lossy().replace('/', "\\");
    if cfg!(windows) {
        cleaned.to_lowercase()
    } else {
        cleaned
    }
}
