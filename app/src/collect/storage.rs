//! Storage: mounted volumes (statfs capacity plus purgeable space, as Stats and
//! Finder count it), disk throughput from IOBlockStorageDriver.

use crate::ffi;
use objc2::rc::Retained;
use objc2_foundation::{NSArray, NSFileManager, NSNumber, NSString, NSURL, NSVolumeEnumerationOptions};
use std::time::Instant;

#[derive(Clone, Default)]
pub struct Volume {
    pub name: String,
    pub total: u64,
    pub available: u64,
    pub internal: bool,
    pub removable: bool,
    pub root: bool,
    pub format: String,
}

#[derive(Clone, Default)]
pub struct DiskSnap {
    pub volumes: Vec<Volume>,
    pub read_rate: f64,
    pub write_rate: f64,
    pub read_total: u64,
    pub write_total: u64,
    /// NVMe SMART of the disk behind `/` (temperature, health).
    pub smart: Option<crate::collect::smart::Smart>,
}

// Capacity comes from statfs (cheap, same numbers as `df`); the slower
// NSFileManager metadata lookup only runs when the set of mounts changes.
const KEYS: [&str; 6] = [
    "NSURLVolumeNameKey",
    "NSURLVolumeIsInternalKey",
    "NSURLVolumeIsRemovableKey",
    "NSURLVolumeIsRootFileSystemKey",
    "NSURLVolumeLocalizedFormatDescriptionKey",
    "NSURLVolumeIsLocalKey",
];

/// (mount path, volume metadata without capacity)
fn volume_meta() -> Vec<(String, Volume)> {
    let keys: Vec<Retained<NSString>> = KEYS.iter().map(|k| NSString::from_str(k)).collect();
    let refs: Vec<&NSString> = keys.iter().map(|k| &**k).collect();
    let arr = NSArray::from_slice(&refs);
    let fm = NSFileManager::defaultManager();
    let urls = fm.mountedVolumeURLsIncludingResourceValuesForKeys_options(Some(&arr), NSVolumeEnumerationOptions::SkipHiddenVolumes);
    let mut out = Vec::new();
    for url in urls.iter().flat_map(|a| a.iter()) {
        let url: Retained<NSURL> = url;
        let Ok(vals) = url.resourceValuesForKeys_error(&arr) else { continue };
        let flag = |k: &NSString| -> bool {
            vals.objectForKey(k).and_then(|o| ffi::cast::<NSNumber>(&o).map(|n| n.boolValue())).unwrap_or(false)
        };
        let s = |k: &NSString| vals.objectForKey(k).and_then(|o| ffi::cast::<NSString>(&o).map(|s| s.to_string()));
        // Network shares are skipped: not this Mac's storage, and statfs on a
        // stalled share could block the collector thread.
        if !flag(&keys[5]) {
            continue;
        }
        let path = url.path().map(|p| p.to_string()).unwrap_or_default();
        out.push((
            path.clone(),
            Volume {
                name: s(&keys[0]).unwrap_or(path),
                internal: flag(&keys[1]),
                removable: flag(&keys[2]),
                root: flag(&keys[3]),
                format: s(&keys[4]).unwrap_or_default(),
                ..Default::default()
            },
        ));
    }
    out
}

/// (name, total bytes) of the volume mounted at `/`.
pub fn root_volume() -> Option<(String, u64)> {
    let (total, _) = capacity("/")?;
    let url = NSURL::fileURLWithPath(&NSString::from_str("/"));
    let key = NSString::from_str("NSURLVolumeNameKey");
    let vals = url.resourceValuesForKeys_error(&NSArray::from_slice(&[&*key])).ok()?;
    let name = vals.objectForKey(&key).and_then(|o| ffi::cast::<NSString>(&o).map(|s| s.to_string())).unwrap_or_else(|| "/".into());
    Some((name, total))
}

fn mount_paths() -> Vec<String> {
    let mut p: *mut libc::statfs = std::ptr::null_mut();
    let n = unsafe { libc::getmntinfo(&mut p, libc::MNT_NOWAIT) };
    let mut out: Vec<String> = (0..n.max(0) as usize)
        .map(|i| unsafe { std::ffi::CStr::from_ptr((*p.add(i)).f_mntonname.as_ptr()) }.to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

fn capacity(path: &str) -> Option<(u64, u64)> {
    let c = std::ffi::CString::new(path).ok()?;
    let mut st: libc::statfs = unsafe { std::mem::zeroed() };
    (unsafe { libc::statfs(c.as_ptr(), &mut st) } == 0)
        .then(|| (st.f_blocks * st.f_bsize as u64, st.f_bavail * st.f_bsize as u64))
}

/// Bytes the system can free on demand (caches, snapshots): Finder's "important
/// usage" capacity minus what statfs reports. Stats adds the same figure
/// (CSDiskSpaceGetRecoveryEstimate) to free space.
fn purgeable(path: &str, available: u64) -> u64 {
    let url = NSURL::fileURLWithPath(&NSString::from_str(path));
    let key = NSString::from_str("NSURLVolumeAvailableCapacityForImportantUsageKey");
    let Ok(vals) = url.resourceValuesForKeys_error(&NSArray::from_slice(&[&*key])) else { return 0 };
    let important = vals.objectForKey(&key).and_then(|o| ffi::cast::<NSNumber>(&o).map(|n| n.longLongValue())).unwrap_or(0);
    (important.max(0) as u64).saturating_sub(available)
}

pub struct VolumeCollector {
    mounts: Vec<String>,
    meta: Vec<(String, Volume)>,
    refreshed: Option<Instant>,
    /// path -> (when, purgeable bytes); refreshed every 60 s like Stats.
    purge: std::collections::HashMap<String, (Instant, u64)>,
}

impl VolumeCollector {
    pub fn new() -> Self {
        VolumeCollector { mounts: vec![], meta: vec![], refreshed: None, purge: Default::default() }
    }

    pub fn sample(&mut self) -> Vec<Volume> {
        let mounts = mount_paths();
        let stale = self.refreshed.is_none_or(|t| t.elapsed().as_secs() > 300);
        if mounts != self.mounts || stale {
            self.meta = volume_meta();
            self.mounts = mounts;
            self.refreshed = Some(Instant::now());
        }
        let purge = &mut self.purge;
        let mut out: Vec<Volume> = self
            .meta
            .iter()
            .filter_map(|(path, v)| {
                let (total, available) = capacity(path)?;
                if total == 0 {
                    return None;
                }
                let p = match purge.get(path) {
                    Some((t, p)) if t.elapsed().as_secs() < 60 => *p,
                    _ => {
                        let p = purgeable(path, available);
                        purge.insert(path.clone(), (Instant::now(), p));
                        p
                    }
                };
                let available = (available + p).min(total);
                Some(Volume { total, available, ..v.clone() })
            })
            .collect();
        out.sort_by_key(|v| (!v.root, !v.internal, v.name.clone()));
        out
    }
}

fn io_totals() -> (u64, u64) {
    let (mut r, mut w) = (0u64, 0u64);
    ffi::each_service("IOBlockStorageDriver", |s| {
        if let Some(st) = ffi::prop_dict(s, "Statistics") {
            r += ffi::get_i64(&st, "Bytes (Read)").unwrap_or(0) as u64;
            w += ffi::get_i64(&st, "Bytes (Write)").unwrap_or(0) as u64;
        }
    });
    (r, w)
}

pub struct DiskIoCollector {
    prev: Option<(Instant, u64, u64)>,
}

impl DiskIoCollector {
    pub fn new() -> Self {
        DiskIoCollector { prev: None }
    }
    /// (read B/s, write B/s, read total, write total)
    pub fn sample(&mut self) -> (f64, f64, u64, u64) {
        let (r, w) = io_totals();
        let now = Instant::now();
        let mut rates = (0.0, 0.0);
        if let Some((t0, pr, pw)) = self.prev {
            let dt = now.duration_since(t0).as_secs_f64();
            if dt > 0.05 {
                rates = (r.saturating_sub(pr) as f64 / dt, w.saturating_sub(pw) as f64 / dt);
            }
        }
        self.prev = Some((now, r, w));
        (rates.0, rates.1, r, w)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore] // prints the live volume list: cargo test --release volumes -- --ignored --nocapture
    fn volumes_list() {
        for v in super::VolumeCollector::new().sample() {
            println!("{} internal={} removable={} root={} total={} avail={} {}", v.name, v.internal, v.removable, v.root, v.total, v.available, v.format);
        }
    }
}
