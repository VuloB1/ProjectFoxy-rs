use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct AppSettings {
    pub path: PathBuf,
    pub values: HashMap<String, String>,
}

impl AppSettings {
    pub fn load() -> Self {
        let path = settings_file();
        let mut settings = Self {
            path: path.clone(),
            values: HashMap::new(),
        };
        if let Ok(text) = fs::read_to_string(&path) {
            settings.parse(&text);
        } else if !path.exists() && !portable() {
            // First run: start from the C++/Qt viewer's preferences, leaving its file alone.
            if let Ok(text) = fs::read_to_string(dirs_cache().join(r"ProjectFoxy\ProjectFoxy\settings.ini")) {
                settings.adopt_original(&text);
            }
        }
        settings
    }

    fn adopt_original(&mut self, text: &str) {
        self.parse(text);
        for (old, new) in [("strip/thumbSize", "view/stripThumbSize"), ("strip/columns", "view/stripColumns"), ("strip/mode", "view/stripMode")] {
            if let Some(v) = self.values.remove(old) {
                self.values.insert(new.into(), v);
            }
        }
        for key in ["window/startWithWindows", "update/lastCheck", "update/skipped"] {
            self.values.remove(key);
        }
        if let Some(v) = self.values.get_mut("ui/festiveOff") {
            *v = if v.starts_with('@') { String::new() } else { v.replace(' ', "") };
        }
    }

    fn parse(&mut self, text: &str) {
        let mut section = String::new();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                section = line[1..line.len() - 1].to_string();
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                let key = if section.is_empty() {
                    k.trim().to_string()
                } else {
                    format!("{}/{}", section, k.trim())
                };
                self.values.insert(key, v.trim().to_string());
            }
        }
    }

    pub fn get(&self, key: &str, default: &str) -> String {
        self.values
            .get(key)
            .cloned()
            .unwrap_or_else(|| default.to_string())
    }

    pub fn get_bool(&self, key: &str, default: bool) -> bool {
        match self.values.get(key).map(|s| s.as_str()) {
            Some("true") | Some("1") => true,
            Some("false") | Some("0") => false,
            _ => default,
        }
    }

    pub fn get_i32(&self, key: &str, default: i32) -> i32 {
        self.values
            .get(key)
            .and_then(|s| s.parse().ok())
            .unwrap_or(default)
    }

    pub fn set(&mut self, key: &str, value: impl ToString) {
        self.values.insert(key.to_string(), value.to_string());
    }

    pub fn save(&self) -> std::io::Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut sections: HashMap<String, Vec<(String, String)>> = HashMap::new();
        for (key, value) in &self.values {
            if let Some((section, name)) = key.split_once('/') {
                sections
                    .entry(section.to_string())
                    .or_default()
                    .push((name.to_string(), value.clone()));
            } else {
                sections
                    .entry(String::new())
                    .or_default()
                    .push((key.clone(), value.clone()));
            }
        }
        let mut out = String::new();
        let mut names: Vec<_> = sections.keys().cloned().collect();
        names.sort();
        for section in names {
            if !section.is_empty() {
                out.push_str(&format!("[{section}]\n"));
            }
            let mut rows = sections.remove(&section).unwrap_or_default();
            rows.sort_by(|a, b| a.0.cmp(&b.0));
            for (k, v) in rows {
                out.push_str(&format!("{k}={v}\n"));
            }
            out.push('\n');
        }
        fs::write(&self.path, out)
    }
}

pub fn portable() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("portable.txt").exists()))
        .unwrap_or(false)
}

pub fn config_dir() -> PathBuf {
    if portable() {
        return std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("datos")))
            .unwrap_or_else(|| PathBuf::from("datos"));
    }
    dirs_config().join("ProjectFoxy")
}

pub fn cache_dir() -> PathBuf {
    if portable() {
        config_dir().join("cache")
    } else {
        dirs_cache().join("ProjectFoxy")
    }
}

pub fn settings_file() -> PathBuf {
    config_dir().join("settings.ini")
}

fn dirs_config() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        return PathBuf::from(appdata);
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".config");
    }
    PathBuf::from(".")
}

fn dirs_cache() -> PathBuf {
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(local);
    }
    dirs_config()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adopts_the_original_preferences() {
        let mut s = AppSettings { path: PathBuf::new(), values: HashMap::new() };
        s.adopt_original("[strip]\nmode=auto\n[ui]\nfestiveOff=easter, halloween\nlanguage=en\n[window]\nstartWithWindows=true\n");
        assert_eq!(s.get("view/stripMode", ""), "auto");
        assert_eq!(s.get("ui/festiveOff", ""), "easter,halloween");
        assert_eq!(s.get("ui/language", ""), "en");
        assert!(!s.values.contains_key("window/startWithWindows"));
    }
}
