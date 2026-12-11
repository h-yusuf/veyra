//! Clock module (port of Stats Modules/Clock): a list of clocks, each a name,
//! time zone, Unicode date format and calendar, formatted with NSDateFormatter
//! exactly as Stats does. No collector: the time is read when drawn.

use crate::prefs::Prefs;
use objc2::rc::Retained;
use objc2_foundation::{NSCalendar, NSCalendarUnit, NSDate, NSDateFormatter, NSString, NSTimeZone};
use std::collections::HashMap;

pub const LIST: &str = "clock.list";
/// Field separator inside one list entry (the list itself uses 0x1f).
const FS: char = '\u{1e}';

#[derive(Clone, Debug, PartialEq)]
pub struct Clock {
    pub name: String,
    /// "local", a UTC offset key ("5:30", "-4") or an IANA identifier.
    pub tz: String,
    pub format: String,
    pub calendar: String,
    /// Shown in the menu bar widget.
    pub enabled: bool,
    /// Shown in the popup (Stats `popupState`).
    pub popup: bool,
}

impl Clock {
    /// Stats `Clock.local`.
    pub fn local() -> Clock {
        Clock {
            name: "Local time".into(),
            tz: "local".into(),
            format: "yyyy-MM-dd HH:mm:ss".into(),
            calendar: "gregorian".into(),
            enabled: true,
            popup: true,
        }
    }

    /// Stats `addNewClock`: "Clock <count>" with the local clock's zone and format.
    pub fn new_nth(n: usize) -> Clock {
        Clock { name: format!("Clock {n}"), ..Clock::local() }
    }

    pub fn formatted(&self, unix: f64) -> String {
        format_at(&self.format, &self.tz, &self.calendar, unix)
    }

    fn encode(&self) -> String {
        let b = |v: bool| if v { "1" } else { "0" };
        [b(self.enabled), b(self.popup), &self.name, &self.tz, &self.format, &self.calendar].map(clean).join(&FS.to_string())
    }

    fn decode(s: &str) -> Option<Clock> {
        let f: Vec<&str> = s.split(FS).collect();
        let [enabled, popup, name, tz, format, calendar] = f[..] else { return None };
        Some(Clock {
            name: name.into(),
            tz: tz.into(),
            format: format.into(),
            calendar: if calendar.is_empty() { "gregorian".into() } else { calendar.into() },
            enabled: enabled == "1",
            popup: popup == "1",
        })
    }
}

/// Control characters would split the prefs line or the list.
pub fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect()
}

/// The clocks; Stats falls back to the local clock when none are stored.
pub fn list(p: &Prefs) -> Vec<Clock> {
    let v: Vec<Clock> = p.list(LIST).iter().filter_map(|s| Clock::decode(s)).collect();
    if v.is_empty() {
        vec![Clock::local()]
    } else {
        v
    }
}

pub fn set_list(p: &mut Prefs, v: &[Clock]) {
    p.set_list(LIST, v.iter().map(Clock::encode).collect());
}

/// Seconds east of GMT for Stats' offset keys ("-4:30", "5:45", "0"); None
/// when neither part is a number. Like Stats, a part that fails to parse counts as 0.
pub fn offset_secs(tz: &str) -> Option<i64> {
    let mut parts = tz.split(':');
    let h: Option<i64> = parts.next().and_then(|s| s.parse().ok());
    let m: Option<i64> = parts.next().and_then(|s| s.parse().ok());
    if h.is_none() && m.is_none() {
        return None;
    }
    let (h, m) = (h.unwrap_or(0), m.unwrap_or(0));
    // Stats gives the minutes the hour's sign ("-4:30" = -4 h 30 min).
    Some(h * 3600 + if h < 0 { -m * 60 } else { m * 60 })
}

/// Stats popup: "GMT+2", "GMT-4:30".
pub fn gmt_label(secs: i64) -> String {
    let sign = if secs < 0 { '-' } else { '+' };
    let (h, m) = (secs.abs() / 3600, secs.abs() / 60 % 60);
    if m == 0 {
        format!("GMT{sign}{h}")
    } else {
        format!("GMT{sign}{h}:{m:02}")
    }
}

/// True when a Unicode date pattern shows seconds (s, S, A outside quotes).
pub fn has_seconds(fmt: &str) -> bool {
    let mut quoted = false;
    fmt.chars().any(|c| {
        if c == '\'' {
            quoted = !quoted;
        }
        !quoted && matches!(c, 's' | 'S' | 'A')
    })
}

/// Hour (0-23), minute, second at `unix` for a zone `offset` seconds east of GMT.
pub fn hms(unix: f64, offset: i64) -> (u32, u32, u32) {
    let s = (unix.floor() as i64 + offset).rem_euclid(86400);
    ((s / 3600) as u32, (s / 60 % 60) as u32, (s % 60) as u32)
}

/// Calendar days the remote zone is ahead of the local one (Stats "EEE · +1").
pub fn day_diff(unix: f64, remote: i64, local: i64) -> i64 {
    let day = |off: i64| (unix.floor() as i64 + off).div_euclid(86400);
    day(remote) - day(local)
}

/// Days since 1970-01-01 for a proleptic Gregorian date (H. Hinnant).
fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = (if m <= 2 { y - 1 } else { y }) as i64;
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}

/// (year, month, day) for days since 1970-01-01.
fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    ((yoe + era * 400 + (m <= 2) as i64) as i32, m, d)
}

/// Stats CalendarView weeks for a month: (year, month, day) per cell, padded
/// with the neighbouring months; always six weeks. `first_weekday`: 1 = Sunday … 7 = Saturday.
pub fn month_grid(year: i32, month: u32, first_weekday: u32) -> Vec<[(i32, u32, u32); 7]> {
    let first = days_from_civil(year, month, 1);
    // 1970-01-01 was a Thursday (weekday 5).
    let weekday = (first + 4).rem_euclid(7) + 1;
    let lead = (weekday + 7 - first_weekday as i64) % 7;
    // Stats always closes with a padded week (a full one when the month ends
    // flush), then tops up once when under six: that is always six weeks.
    (0..6).map(|w| std::array::from_fn(|i| civil_from_days(first - lead + w * 7 + i as i64))).collect()
}

pub fn now_unix() -> f64 {
    NSDate::now().timeIntervalSince1970()
}

/// Seconds until the shown text can next change: the next second, or minute.
pub fn until_next(unix: f64, seconds: bool) -> f64 {
    let step = if seconds { 1.0 } else { 60.0 };
    step - unix.rem_euclid(step)
}

/// Stats `TimeZone(from:)`: identifier, "local", else an offset key (GMT when unparsable).
pub fn time_zone(tz: &str) -> Retained<NSTimeZone> {
    if tz == "local" {
        return NSTimeZone::localTimeZone();
    }
    NSTimeZone::timeZoneWithName(&NSString::from_str(tz))
        .unwrap_or_else(|| NSTimeZone::timeZoneForSecondsFromGMT(offset_secs(tz).unwrap_or(0) as isize))
}

/// Seconds east of GMT of `tz` at `unix`.
pub fn zone_offset(tz: &str, unix: f64) -> i64 {
    time_zone(tz).secondsFromGMTForDate(&NSDate::dateWithTimeIntervalSince1970(unix)) as i64
}

thread_local! {
    /// Stats caches one DateFormatter per calendar|zone|format.
    static FORMATTERS: std::cell::RefCell<HashMap<String, Retained<NSDateFormatter>>> = Default::default();
}

/// `format` rendered at `unix` in `tz` with `calendar` (Stats `Clock_t.formatted`).
pub fn format_at(format: &str, tz: &str, calendar: &str, unix: f64) -> String {
    FORMATTERS.with(|c| {
        let mut c = c.borrow_mut();
        if c.len() > 64 {
            c.clear();
        }
        let f = c.entry(format!("{calendar}|{tz}|{format}")).or_insert_with(|| {
            let f = NSDateFormatter::new();
            let zone = time_zone(tz);
            let cal = NSCalendar::calendarWithIdentifier(&NSString::from_str(calendar))
                .or_else(|| NSCalendar::calendarWithIdentifier(&NSString::from_str("gregorian")));
            if let Some(cal) = cal {
                cal.setTimeZone(&zone);
                f.setCalendar(Some(&cal));
            }
            f.setDateFormat(Some(&NSString::from_str(format)));
            f.setTimeZone(Some(&zone));
            f
        });
        f.stringFromDate(&NSDate::dateWithTimeIntervalSince1970(unix)).to_string()
    })
}

/// Stats `Clock.zones`: (key, title); an empty key is a separator.
pub fn zones() -> Vec<(String, String)> {
    const OFFSETS: [&str; 36] = [
        "-12", "-11", "-10", "-9", "-8", "-7", "-6", "-5", "-4:30", "-4", "-3:30", "-3", "-2", "-1", "0", "1", "2", "3", "3:30", "4", "4:30",
        "5", "5:30", "5:45", "6", "6:30", "7", "8", "9", "9:30", "10", "10:30", "11", "12", "13", "14",
    ];
    let mut v = vec![("local".to_string(), "Local".to_string()), (String::new(), String::new())];
    for k in OFFSETS {
        let s = offset_secs(k).unwrap_or(0);
        let title = if s == 0 { "UTC".to_string() } else { format!("UTC{}{}:{:02}", if s < 0 { '-' } else { '+' }, s.abs() / 3600, s.abs() / 60 % 60) };
        v.push((k.to_string(), title));
    }
    v.push((String::new(), String::new()));
    v.extend(NSTimeZone::knownTimeZoneNames().iter().map(|n| (n.to_string(), n.to_string())));
    v
}

/// Stats `Clock.calendars`: identifiers this macOS supports, with localized names.
pub fn calendars() -> Vec<(String, String)> {
    const IDS: [&str; 27] = [
        "gregorian", "buddhist", "chinese", "coptic", "ethiopic", "ethioaa", "hebrew", "iso8601", "indian", "islamic", "islamic-civil",
        "japanese", "persian", "roc", "islamic-tbla", "islamic-umalqura", "bangla", "gujarati", "kannada", "malayalam", "marathi", "odia",
        "tamil", "telugu", "vikram", "dangi", "vietnamese",
    ];
    let locale = objc2_foundation::NSLocale::currentLocale();
    IDS.iter()
        .filter(|id| NSCalendar::calendarWithIdentifier(&NSString::from_str(id)).is_some())
        .map(|id| {
            let name = locale.localizedStringForCalendarIdentifier(&NSString::from_str(id)).map(|s| s.to_string());
            (id.to_string(), name.unwrap_or_else(|| id.to_string()))
        })
        .collect()
}

/// Local (year, month, day) today (Stats CalendarView uses `Calendar.current`).
pub fn today() -> (i32, u32, u32) {
    let unix = now_unix();
    civil_from_days((unix.floor() as i64 + zone_offset("local", unix)).div_euclid(86400))
}

pub fn first_weekday() -> u32 {
    NSCalendar::currentCalendar().firstWeekday() as u32
}

/// Locale week of year of a local date.
pub fn week_of_year(y: i32, m: u32, d: u32) -> i64 {
    let noon = days_from_civil(y, m, d) as f64 * 86400.0 + 43200.0;
    let date = NSDate::dateWithTimeIntervalSince1970(noon - zone_offset("local", noon) as f64);
    NSCalendar::currentCalendar().component_fromDate(NSCalendarUnit::WeekOfYear, &date) as i64
}

/// Locale short weekday names, starting at the locale's first weekday.
pub fn weekday_symbols() -> Vec<String> {
    let cal = NSCalendar::currentCalendar();
    let s: Vec<String> = cal.shortWeekdaySymbols().iter().map(|x| x.to_string()).collect();
    let k = (cal.firstWeekday() as usize).saturating_sub(1) % s.len().max(1);
    s[k..].iter().chain(&s[..k]).cloned().collect()
}

pub fn month_name(m: u32) -> String {
    NSCalendar::currentCalendar().standaloneMonthSymbols().iter().nth(m as usize - 1).map(|s| s.to_string()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_list_is_local_clock() {
        let p = Prefs::in_memory();
        let v = list(&p);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].name, "Local time");
        assert_eq!(v[0].format, "yyyy-MM-dd HH:mm:ss");
        assert_eq!(v[0].tz, "local");
        assert_eq!(v[0].calendar, "gregorian");
        assert!(v[0].enabled && v[0].popup);
    }

    #[test]
    fn list_roundtrips_through_prefs_file() {
        let mut p = Prefs::in_memory();
        let tokyo = Clock { name: "Tokyo = HQ".into(), tz: "Asia/Tokyo".into(), format: "HH:mm 'o''clock'".into(), calendar: "japanese".into(), enabled: false, popup: true };
        let v = vec![Clock::local(), tokyo];
        set_list(&mut p, &v);
        let mut q = Prefs::in_memory();
        q.set_list(LIST, Prefs::parse_lists(&p.serialize()).remove(LIST).unwrap_or_default());
        assert_eq!(list(&q), v);
    }

    #[test]
    fn separators_in_fields_cannot_break_the_list() {
        let mut p = Prefs::in_memory();
        let c = Clock { name: "a\u{1e}b\u{1f}c\nd".into(), ..Clock::local() };
        set_list(&mut p, &[c]);
        let mut q = Prefs::in_memory();
        q.set_list(LIST, Prefs::parse_lists(&p.serialize()).remove(LIST).unwrap_or_default());
        assert_eq!(list(&q)[0].name, "abcd");
    }

    #[test]
    fn offset_keys_follow_stats() {
        assert_eq!(offset_secs("0"), Some(0));
        assert_eq!(offset_secs("-4:30"), Some(-16200));
        assert_eq!(offset_secs("5:45"), Some(20700));
        assert_eq!(offset_secs("14"), Some(50400));
        assert_eq!(offset_secs("local"), None);
        assert_eq!(offset_secs("Europe/Paris"), None);
    }

    #[test]
    fn gmt_label_matches_stats() {
        assert_eq!(gmt_label(7200), "GMT+2");
        assert_eq!(gmt_label(-16200), "GMT-4:30");
        assert_eq!(gmt_label(20700), "GMT+5:45");
        assert_eq!(gmt_label(0), "GMT+0");
    }

    #[test]
    fn seconds_detection_ignores_quoted_text() {
        assert!(has_seconds("yyyy-MM-dd HH:mm:ss"));
        assert!(has_seconds("HH:mm:ss.SSS"));
        assert!(!has_seconds("HH:mm"));
        assert!(!has_seconds("HH:mm 'secs'"));
        assert!(!has_seconds("EEE d MMM"));
    }

    #[test]
    fn formats_in_zone_and_calendar() {
        let t = 1679579107.0; // 2023-03-23 13:45:07 UTC
        assert_eq!(format_at("yyyy-MM-dd HH:mm:ss", "0", "gregorian", t), "2023-03-23 13:45:07");
        assert_eq!(format_at("HH:mm", "Asia/Tokyo", "gregorian", t), "22:45");
        assert_eq!(format_at("HH:mm", "-4:30", "gregorian", t), "09:15");
        assert_eq!(format_at("HH:mm 'h'", "5:45", "gregorian", t), "19:30 h");
        assert_eq!(format_at("yyyy", "0", "buddhist", t), "2566");
        // Stats TimeZone(from:): unparsable keys end up at GMT, partial ones keep the hour.
        assert_eq!(zone_offset("Nowhere/Atlantis", t), 0);
        assert_eq!(zone_offset("5:xx", t), 18000);
        assert_eq!(zone_offset("Asia/Kolkata", t), 19800);
    }

    #[test]
    fn wakes_on_the_next_boundary() {
        assert!((until_next(1679579107.25, true) - 0.75).abs() < 1e-9);
        assert!((until_next(1679579107.0, false) - 53.0).abs() < 1e-9);
    }

    #[test]
    fn zone_list_follows_stats() {
        let z = zones();
        assert_eq!(z[0], ("local".to_string(), "Local".to_string()));
        assert!(z.contains(&("-4:30".to_string(), "UTC-4:30".to_string())));
        assert!(z.contains(&("0".to_string(), "UTC".to_string())));
        assert!(z.contains(&("5:45".to_string(), "UTC+5:45".to_string())));
        assert!(z.iter().any(|(k, _)| k == "Europe/Paris"));
        assert_eq!(calendars()[0].0, "gregorian");
    }

    #[test]
    fn hands_in_zone() {
        // 2023-03-23 13:45:07 UTC
        let t = 1679579107.0;
        assert_eq!(hms(t, 0), (13, 45, 7));
        assert_eq!(hms(t, 19800), (19, 15, 7)); // +5:30
        assert_eq!(hms(t, -36000), (3, 45, 7)); // -10
    }

    #[test]
    fn day_diff_crosses_midnight() {
        let t = 1679579107.0; // 13:45 UTC
        assert_eq!(day_diff(t, 14 * 3600, 0), 1); // 03:45 next day
        assert_eq!(day_diff(t, -14 * 3600, 0), -1); // 23:45 the day before
        assert_eq!(day_diff(t, 3600, 0), 0);
    }

    #[test]
    fn month_grid_march_2023() {
        // 1 March 2023 is a Wednesday. Sunday-first: 3 days of February first.
        // Stats always closes with a padded week, then tops up to six once.
        let g = month_grid(2023, 3, 1);
        assert_eq!(g.len(), 6);
        assert_eq!(g[0][0], (2023, 2, 26));
        assert_eq!(g[0][3], (2023, 3, 1));
        assert_eq!(g[4][5], (2023, 3, 31));
        assert_eq!(g[4][6], (2023, 4, 1));
        assert_eq!(g[5][0], (2023, 4, 2));
        // Monday-first.
        let g = month_grid(2023, 3, 2);
        assert_eq!(g[0][0], (2023, 2, 27));
        assert_eq!(g[0][2], (2023, 3, 1));
    }

    #[test]
    fn month_grid_pads_short_month_and_wraps_year() {
        // February 2015 starts on Sunday and fills exactly 4 weeks: Stats adds one.
        let g = month_grid(2015, 2, 1);
        assert_eq!(g.len(), 6);
        assert_eq!(g[4][0], (2015, 3, 1));
        assert_eq!(g[5][0], (2015, 3, 8));
        // January 2023 starts on Sunday: previous month is December 2022 (none shown).
        let g = month_grid(2023, 1, 2);
        assert_eq!(g[0][0], (2022, 12, 26));
        let g = month_grid(2022, 12, 1);
        assert_eq!(*g.last().unwrap().last().unwrap(), (2023, 1, 7));
    }
}
