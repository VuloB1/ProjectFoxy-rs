use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenamePlan {
    pub ok: bool,
    pub names: Vec<String>,
    pub error: String,
}

pub fn plan_rename(paths: &[PathBuf], base: &str, start: i32, digits: usize) -> RenamePlan {
    let fail = |error: &str| RenamePlan {
        ok: false,
        names: Vec::new(),
        error: error.into(),
    };
    if paths.is_empty() {
        return fail("No hay archivos elegidos.");
    }
    if base.trim().is_empty() {
        return fail("Escribe el nombre base.");
    }
    if base.chars().any(|c| "<>:\"/\\|?*".contains(c) || (c as u32) < 32) {
        return fail("El nombre no puede llevar los caracteres  < > : \" / \\ | ? *");
    }
    if base.ends_with(' ') || base.ends_with('.') {
        return fail("El nombre no puede terminar en espacio ni en punto.");
    }
    let digits = digits.max(1);
    let chosen: Vec<String> = paths.iter().map(|p| path_key(p)).collect();
    let mut names = Vec::new();
    let mut number = start;
    for path in paths {
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        let name = if ext.is_empty() {
            format!("{base}{number:0digits$}")
        } else {
            format!("{base}{number:0digits$}.{ext}")
        };
        let target = path.parent().unwrap_or(path).join(&name);
        if target.exists() && !chosen.iter().any(|k| k == &path_key(&target)) {
            return fail(&format!("«{name}» ya existe en la carpeta y no está entre los archivos elegidos."));
        }
        names.push(name);
        number += 1;
    }
    RenamePlan {
        ok: true,
        names,
        error: String::new(),
    }
}

pub fn apply_rename(paths: &[PathBuf], base: &str, start: i32, digits: usize) -> Result<Vec<PathBuf>, String> {
    let plan = plan_rename(paths, base, start, digits);
    if !plan.ok {
        return Err(plan.error);
    }
    let mut temps = Vec::new();
    for (i, path) in paths.iter().enumerate() {
        let mut temp = path.with_file_name(format!(
            "{}.renaming_tmp",
            path.file_name().unwrap_or_default().to_string_lossy()
        ));
        let mut n = 2;
        while temp.exists() {
            temp = path.with_file_name(format!(
                "{}.renaming_tmp{n}",
                path.file_name().unwrap_or_default().to_string_lossy()
            ));
            n += 1;
        }
        if std::fs::rename(path, &temp).is_err() {
            rollback_temps(paths, &temps, i, &[], 0);
            return Err(format!(
                "No se pudo renombrar «{}» (¿está abierto en otro programa?). No se cambió nada.",
                path.file_name().unwrap_or_default().to_string_lossy()
            ));
        }
        temps.push(temp);
    }
    let mut finals = Vec::new();
    for (i, path) in paths.iter().enumerate() {
        let dest = path.parent().unwrap_or(path).join(&plan.names[i]);
        if std::fs::rename(&temps[i], &dest).is_err() {
            rollback_temps(paths, &temps, paths.len(), &finals, i);
            return Err(format!("No se pudo crear «{}». No se cambió nada.", plan.names[i]));
        }
        finals.push(dest);
    }
    Ok(finals)
}

fn rollback_temps(paths: &[PathBuf], temps: &[PathBuf], moved_to_temp: usize, finals: &[PathBuf], moved_to_final: usize) {
    for i in (0..moved_to_final).rev() {
        let _ = std::fs::rename(&finals[i], &temps[i]);
    }
    for i in (0..moved_to_temp).rev() {
        let _ = std::fs::rename(&temps[i], &paths[i]);
    }
}

fn path_key(path: &Path) -> String {
    let cleaned = path.to_string_lossy().replace('/', "\\");
    if cfg!(windows) {
        cleaned.to_lowercase()
    } else {
        cleaned
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_numbers_from_the_start() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.jpg");
        let b = dir.path().join("b.png");
        std::fs::write(&a, b"x").unwrap();
        std::fs::write(&b, b"y").unwrap();
        let plan = plan_rename(&[a, b], "viaje_", 7, 3);
        assert!(plan.ok);
        assert_eq!(plan.names, vec!["viaje_007.jpg", "viaje_008.png"]);
    }

    #[test]
    fn plan_refuses_a_taken_name() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.jpg");
        let taken = dir.path().join("foto01.jpg");
        std::fs::write(&a, b"x").unwrap();
        std::fs::write(&taken, b"z").unwrap();
        let plan = plan_rename(&[a], "foto", 1, 2);
        assert!(!plan.ok);
        assert!(plan.error.contains("foto01.jpg"));
    }

    #[test]
    fn apply_swaps_names_without_losing_files() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.jpg");
        let b = dir.path().join("b.jpg");
        std::fs::write(&a, b"one").unwrap();
        std::fs::write(&b, b"two").unwrap();
        let finals = apply_rename(&[b.clone(), a.clone()], "x", 1, 1).unwrap();
        assert_eq!(std::fs::read(&finals[0]).unwrap(), b"two");
        assert_eq!(std::fs::read(&finals[1]).unwrap(), b"one");
        assert!(!a.exists());
        assert!(!b.exists());
    }
}
