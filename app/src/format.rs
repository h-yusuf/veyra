//! Unit formatting (macOS uses decimal units: 1 KB = 1000 bytes).

pub fn bytes(b: u64) -> String {
    let b = b as f64;
    let (v, u) = scale(b, &["B", "KB", "MB", "GB", "TB"]);
    if u == "B" { format!("{v:.0} B") } else if v >= 100.0 { format!("{v:.0} {u}") } else { format!("{v:.1} {u}") }
}

/// Bytes per second -> "12.3 MB/s" or bits "98.4 Mb/s".
pub fn rate(bps: f64, bits: bool) -> String {
    if bits {
        let (v, u) = scale(bps * 8.0, &["b/s", "Kb/s", "Mb/s", "Gb/s"]);
        num(v, u)
    } else {
        let (v, u) = scale(bps, &["B/s", "KB/s", "MB/s", "GB/s"]);
        num(v, u)
    }
}

/// Compact form for the menu bar: "1.2M", "340K".
pub fn rate_short(bps: f64, bits: bool) -> String {
    let v = if bits { bps * 8.0 } else { bps };
    let units: &[&str] = if bits { &["b", "Kb", "Mb", "Gb"] } else { &["B", "KB", "MB", "GB"] };
    let (v, u) = scale(v, units);
    let s = if v >= 100.0 || u == units[0] { format!("{v:.0}") } else { format!("{v:.1}") };
    format!("{s} {u}/s")
}

fn num(v: f64, u: &str) -> String {
    if v >= 100.0 { format!("{v:.0} {u}") } else if v >= 10.0 { format!("{v:.1} {u}") } else { format!("{v:.2} {u}") }
}

fn scale<'a>(mut v: f64, units: &[&'a str]) -> (f64, &'a str) {
    let mut i = 0;
    while v >= 1000.0 && i + 1 < units.len() {
        v /= 1000.0;
        i += 1;
    }
    (v, units[i])
}

pub fn pct(f: f32) -> String {
    format!("{:.0}%", (f * 100.0).clamp(0.0, 100.0))
}

pub fn temp(c: f64, fahrenheit: bool) -> String {
    if fahrenheit { format!("{:.0}°F", c * 9.0 / 5.0 + 32.0) } else { format!("{c:.0}°C") }
}

pub fn temp_short(c: f64, fahrenheit: bool) -> String {
    if fahrenheit { format!("{:.0}°", c * 9.0 / 5.0 + 32.0) } else { format!("{c:.0}°") }
}

pub fn minutes(m: i64) -> String {
    if m >= 60 { format!("{}:{:02}", m / 60, m % 60) } else { format!("0:{m:02}") }
}

pub fn gb(b: u64) -> String {
    format!("{:.1} GB", b as f64 / 1_073_741_824.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn units() {
        assert_eq!(rate(0.0, false), "0.00 B/s");
        assert_eq!(rate(1_500.0, false), "1.50 KB/s");
        assert_eq!(rate(12_345_678.0, false), "12.3 MB/s");
        assert_eq!(rate(2_000_000_000.0, false), "2.00 GB/s");
        assert_eq!(rate(1_000_000.0, true), "8.00 Mb/s");
        assert_eq!(rate_short(340_000.0, false), "340 KB/s");
        assert_eq!(bytes(512), "512 B");
        assert_eq!(bytes(250_000_000_000), "250 GB");
        assert_eq!(temp(50.0, true), "122°F");
        assert_eq!(minutes(125), "2:05");
        assert_eq!(pct(0.234), "23%");
    }
}
