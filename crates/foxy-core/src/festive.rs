use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Festival {
    None,
    Halloween,
    DayOfTheDead,
    Christmas,
    NewYear,
    ThreeKings,
    Valentine,
    StPatrick,
    Easter,
}

pub fn festival_key(festival: Festival) -> &'static str {
    match festival {
        Festival::Halloween => "halloween",
        Festival::DayOfTheDead => "muertos",
        Festival::Christmas => "navidad",
        Festival::NewYear => "nuevoano",
        Festival::ThreeKings => "reyes",
        Festival::Valentine => "sanvalentin",
        Festival::StPatrick => "sanpatricio",
        Festival::Easter => "pascua",
        Festival::None => "",
    }
}

pub fn festival_from_key(key: &str) -> Festival {
    match key {
        "halloween" => Festival::Halloween,
        "muertos" => Festival::DayOfTheDead,
        "navidad" => Festival::Christmas,
        "nuevoano" => Festival::NewYear,
        "reyes" => Festival::ThreeKings,
        "sanvalentin" => Festival::Valentine,
        "sanpatricio" => Festival::StPatrick,
        "pascua" => Festival::Easter,
        _ => Festival::None,
    }
}

pub fn festival_on(month: u32, day: u32, year: i32) -> Festival {
    let easter = easter_sunday(year);
    let today = month_day_ord(month, day);
    if today >= month_day_ord(easter.0, easter.1.saturating_sub(7).max(1)) && today <= month_day_ord(easter.0, easter.1 + 1)
    {
        return Festival::Easter;
    }
    match month {
        1 if day <= 2 => Festival::NewYear,
        1 if day <= 6 => Festival::ThreeKings,
        2 if (7..=15).contains(&day) => Festival::Valentine,
        3 if (12..=17).contains(&day) => Festival::StPatrick,
        10 => Festival::Halloween,
        11 if day <= 3 => Festival::DayOfTheDead,
        12 if day <= 26 => Festival::Christmas,
        12 => Festival::NewYear,
        _ => Festival::None,
    }
}

pub fn festival_today() -> Festival {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let (year, month, day) = civil_from_days(days);
    festival_on(month, day, year)
}

fn month_day_ord(month: u32, day: u32) -> u32 {
    month * 32 + day
}

fn easter_sunday(year: i32) -> (u32, u32) {
    let a = year % 19;
    let b = year / 100;
    let c = year % 100;
    let d = b / 4;
    let e = b % 4;
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let i = c / 4;
    let k = c % 4;
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let month = ((h + l - 7 * m + 114) / 31) as u32;
    let day = ((h + l - 7 * m + 114) % 31 + 1) as u32;
    (month, day)
}

fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let year = (y + if month <= 2 { 1 } else { 0 }) as i32;
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn christmas_eve_is_navidad() {
        assert_eq!(festival_on(12, 24, 2026), Festival::Christmas);
        assert_eq!(festival_key(Festival::Christmas), "navidad");
        assert_eq!(festival_from_key("navidad"), Festival::Christmas);
    }
}
