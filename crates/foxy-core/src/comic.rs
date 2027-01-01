use crate::decode::is_image_ext;
use crate::folder::scan_folder;
use crate::natural::natural_compare;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use zip::ZipArchive;

fn zip_error(err: impl std::fmt::Display) -> String {
    let text = err.to_string();
    if text.to_ascii_lowercase().contains("password") || text.to_ascii_lowercase().contains("encrypt") {
        "El archivo ZIP está protegido con contraseña.".into()
    } else {
        text
    }
}

pub struct ComicBook {
    pub title: String,
    pages: Vec<PathBuf>,
    cache_dir: PathBuf,
}

impl ComicBook {
    pub fn is_book_file(path: &Path) -> bool {
        matches!(
            path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str(),
            "cbz" | "zip" | "pdf"
        )
    }

    pub fn open(path: &Path, cache_dir: PathBuf) -> Result<Self, String> {
        fs::create_dir_all(&cache_dir).map_err(|e| e.to_string())?;
        if path.is_dir() {
            let pages = scan_folder(path);
            if pages.is_empty() {
                return Err("La carpeta no tiene imágenes".into());
            }
            return Ok(Self {
                title: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                pages,
                cache_dir,
            });
        }
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        if ext == "pdf" {
            return Err("Esta versión no puede abrir PDF.".into());
        }
        if ext != "cbz" && ext != "zip" {
            let folder = path.parent().unwrap_or(path);
            return Self::open(folder, cache_dir);
        }
        let file = File::open(path).map_err(|e| e.to_string())?;
        let mut zip = ZipArchive::new(file).map_err(zip_error)?;
        let mut names = Vec::new();
        for i in 0..zip.len() {
            let entry = zip.by_index(i).map_err(zip_error)?;
            if entry.is_dir() {
                continue;
            }
            let name = entry.name().replace('\\', "/");
            let ext = Path::new(&name)
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if is_image_ext(&ext) {
                names.push((i, name));
            }
        }
        names.sort_by(|a, b| natural_compare(&a.1, &b.1));
        if names.is_empty() {
            return Err("El archivo no tiene páginas".into());
        }
        let mut pages = Vec::new();
        for (i, name) in names {
            let mut entry = zip.by_index(i).map_err(zip_error)?;
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).map_err(zip_error)?;
            // pages of different folders inside the archive often share a file name
            let dest = cache_dir.join(format!("{i:05}_{}", Path::new(&name).file_name().unwrap_or_default().to_string_lossy()));
            fs::write(&dest, bytes).map_err(|e| e.to_string())?;
            pages.push(dest);
        }
        Ok(Self {
            title: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
            pages,
            cache_dir,
        })
    }

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    pub fn page_file(&self, page: usize) -> Option<&Path> {
        self.pages.get(page).map(|p| p.as_path())
    }

    pub fn close(self) {
        let _ = fs::remove_dir_all(self.cache_dir);
    }
}

pub fn page_size(path: &Path) -> (u32, u32) {
    let Ok((w, h)) = image::image_dimensions(path) else { return (0, 0) };
    if (5..=8).contains(&crate::meta::read_metadata(path).orientation) { (h, w) } else { (w, h) }
}

/// (first page, page count) of everything shown together. A wide page always stands alone.
pub fn build_spreads(sizes: &[(u32, u32)], double: bool, cover_alone: bool) -> Vec<(usize, usize)> {
    let wide = |i: usize| sizes[i].0 > sizes[i].1;
    let mut out = Vec::new();
    let mut i = 0;
    while i < sizes.len() {
        let pair = double && !(cover_alone && i == 0) && !wide(i) && i + 1 < sizes.len() && !wide(i + 1);
        let n = if pair { 2 } else { 1 };
        out.push((i, n));
        i += n;
    }
    out
}

pub fn spread_of_page(spreads: &[(usize, usize)], page: usize) -> usize {
    spreads.iter().position(|&(first, n)| page < first + n).unwrap_or(spreads.len().saturating_sub(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spreads_respect_cover_and_wide_pages() {
        let (p, w) = ((600, 900), (1200, 900));
        let s = build_spreads(&[p, p, p, p, w, p, p], true, true);
        assert_eq!(s, vec![(0, 1), (1, 2), (3, 1), (4, 1), (5, 2)]);
        assert_eq!(spread_of_page(&s, 2), 1);
        assert_eq!(build_spreads(&[p, p], true, false), vec![(0, 2)]);
    }
}
