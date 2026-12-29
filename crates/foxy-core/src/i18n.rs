use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    Es,
    En,
    Pt,
    Ko,
    Zh,
    Ja,
}

impl Language {
    pub fn from_code(code: &str) -> Self {
        match code {
            "en" => Self::En,
            "pt" => Self::Pt,
            "ko" => Self::Ko,
            "zh" => Self::Zh,
            "ja" => Self::Ja,
            _ => Self::Es,
        }
    }

    pub fn system() -> Self {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        match unsafe { GetUserDefaultUILanguage() } & 0x3ff {
            0x0a => Self::Es,
            0x16 => Self::Pt,
            0x12 => Self::Ko,
            0x04 => Self::Zh,
            0x11 => Self::Ja,
            _ => Self::En,
        }
    }

    fn index(self) -> usize {
        match self {
            Self::Es => 0,
            Self::En => 1,
            Self::Pt => 2,
            Self::Ko => 3,
            Self::Zh => 4,
            Self::Ja => 5,
        }
    }
}

fn table() -> &'static HashMap<String, [String; 6]> {
    static TABLE: OnceLock<HashMap<String, [String; 6]>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut map = HashMap::new();
        let text = include_str!("../../../i18n/strings.tsv");
        for line in text.lines() {
            let cols: Vec<&str> = line.split('\t').collect();
            if cols.len() < 6 {
                continue;
            }
            map.insert(
                cols[0].to_string(),
                [
                    cols[0].to_string(),
                    cols[1].to_string(),
                    cols[2].to_string(),
                    cols[3].to_string(),
                    cols[4].to_string(),
                    cols[5].to_string(),
                ],
            );
        }
        map
    })
}

pub fn tr(lang: Language, spanish: &str) -> String {
    table()
        .get(spanish)
        .map(|row| &row[lang.index()])
        .filter(|text| !text.is_empty())
        .cloned()
        .unwrap_or_else(|| spanish.to_string())
}
