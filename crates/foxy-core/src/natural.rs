use std::cmp::Ordering;

pub fn natural_compare(a: &str, b: &str) -> Ordering {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut i = 0;
    let mut j = 0;
    let mut zeros_tie = Ordering::Equal;
    while i < a.len() && j < b.len() {
        if a[i].is_ascii_digit() && b[j].is_ascii_digit() {
            let mut ei = i;
            let mut ej = j;
            while ei < a.len() && a[ei].is_ascii_digit() {
                ei += 1;
            }
            while ej < b.len() && b[ej].is_ascii_digit() {
                ej += 1;
            }
            let mut si = i;
            let mut sj = j;
            while si < ei - 1 && a[si] == '0' {
                si += 1;
            }
            while sj < ej - 1 && b[sj] == '0' {
                sj += 1;
            }
            if ei - si != ej - sj {
                return (ei - si).cmp(&(ej - sj));
            }
            for k in 0..(ei - si) {
                match a[si + k].cmp(&b[sj + k]) {
                    Ordering::Equal => {}
                    other => return other,
                }
            }
            if zeros_tie == Ordering::Equal && (ei - i) != (ej - j) {
                zeros_tie = (ei - i).cmp(&(ej - j));
            }
            i = ei;
            j = ej;
            continue;
        }
        let ca = a[i].to_lowercase().next().unwrap_or(a[i]);
        let cb = b[j].to_lowercase().next().unwrap_or(b[j]);
        match ca.cmp(&cb) {
            Ordering::Equal => {
                i += 1;
                j += 1;
            }
            other => return other,
        }
    }
    match (i < a.len(), j < b.len()) {
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        _ => zeros_tie,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page2_before_page10() {
        assert_eq!(natural_compare("page2.jpg", "page10.jpg"), Ordering::Less);
        assert_eq!(natural_compare("img01.png", "img1.png"), Ordering::Greater);
        assert_eq!(natural_compare("A.jpg", "a.jpg"), Ordering::Equal);
    }
}
