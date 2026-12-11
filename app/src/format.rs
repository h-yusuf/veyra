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

/// Stats "Time format: Long" (printSecondsToHoursMinutesSeconds(short: false)): "45min", "2h", "1h 05min".
pub fn minutes_long(m: i64) -> String {
    let (h, m) = (m / 60, m % 60);
    match (h, m) {
        _ if h < 0 || m < 0 || (h == 0 && m == 0) => "n/a".into(),
        (0, m) => format!("{m:02}min"),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h {m:02}min"),
    }
}

pub fn gb(b: u64) -> String {
    format!("{:.1} GB", b as f64 / 1_073_741_824.0)
}

/// Stats `DiskSize.getReadableMemory`: decimal; "0 KB" below 1 KB, whole KB / MB, one decimal for GB / TB.
pub fn disk_size(b: u64) -> String {
    let b = b as f64;
    match b {
        b if b < 1e3 => "0 KB".into(),
        b if b < 1e6 => format!("{:.0} KB", b / 1e3),
        b if b < 1e9 => format!("{:.0} MB", b / 1e6),
        b if b < 1e12 => format!("{:.1} GB", b / 1e9),
        b => format!("{:.1} TB", b / 1e12),
    }
}

/// Stats RAM values: ByteCountFormatter `.memory`, adaptive. Binary units; KB whole,
/// MB up to 1 decimal, GB+ up to 2, trailing zeros dropped; "0 KB" for zero.
pub fn mem_size(b: u64) -> String {
    match b {
        0 => return "0 KB".into(),
        1 => return "1 byte".into(),
        2..=1023 => return format!("{b} bytes"),
        _ => {}
    }
    let units = [("KB", 0), ("MB", 1), ("GB", 2), ("TB", 2), ("PB", 2)];
    let mut v = b as f64 / 1024.0;
    let mut i = 0;
    loop {
        let k = 10f64.powi(units[i].1);
        let r = (v * k).round() / k;
        // Rounding can carry into the next unit (1023.9 KB -> "1 MB").
        if r >= 1024.0 && i + 1 < units.len() {
            v /= 1024.0;
            i += 1;
            continue;
        }
        let s = format!("{r:.*}", units[i].1 as usize);
        let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { &s };
        return format!("{s} {}", units[i].0);
    }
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

    #[test]
    fn disk_size_matches_stats() {
        assert_eq!(disk_size(999), "0 KB");
        assert_eq!(disk_size(1_400), "1 KB");
        assert_eq!(disk_size(512_000_000), "512 MB");
        assert_eq!(disk_size(94_800_000_000), "94.8 GB");
        assert_eq!(disk_size(150_000_000_000), "150.0 GB");
        assert_eq!(disk_size(2_500_000_000_000), "2.5 TB");
    }

    #[test]
    fn mem_size_matches_byte_count_formatter() {
        // Expected strings from macOS ByteCountFormatter(.memory, adaptive), '.' decimal separator.
        assert_eq!(mem_size(0), "0 KB");
        assert_eq!(mem_size(500), "500 bytes");
        assert_eq!(mem_size(1_024), "1 KB");
        assert_eq!(mem_size(1_536), "2 KB");
        assert_eq!(mem_size(1_048_575), "1 MB");
        assert_eq!(mem_size(536_870_912), "512 MB");
        assert_eq!(mem_size(11_010_048), "10.5 MB");
        assert_eq!(mem_size(6_442_450_944), "6 GB");
        assert_eq!(mem_size(6_463_000_000), "6.02 GB");
        assert_eq!(mem_size(1_000_000_000_000), "931.32 GB");
        assert_eq!(mem_size(1_099_511_627_776), "1 TB");
    }

    #[test]
    fn long_time_matches_stats() {
        // Kit/extensions.swift printSecondsToHoursMinutesSeconds(short: false)
        assert_eq!(minutes_long(45), "45min");
        assert_eq!(minutes_long(5), "05min");
        assert_eq!(minutes_long(120), "2h");
        assert_eq!(minutes_long(65), "1h 05min");
        assert_eq!(minutes_long(0), "n/a");
    }
}
