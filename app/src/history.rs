//! Bounded ring buffer and compact on-disk metric history.

use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const SERIES: usize = 8;

#[derive(Clone, Copy)]
pub struct Sample {
    pub timestamp: u64,
    pub values: [f32; SERIES],
}

pub struct Persistent {
    path: PathBuf,
    retention_days: u64,
    enabled: bool,
}

impl Persistent {
    pub fn new(retention_days: u64, enabled: bool) -> Self {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| "/tmp".into());
        Self {
            path: home.join("Library/Application Support/Veyra/history.tsv"),
            retention_days: retention_days.clamp(1, 7),
            enabled,
        }
    }

    pub fn load(&self) -> Vec<Sample> {
        if !self.enabled { return Vec::new(); }
        let Ok(file) = fs::File::open(&self.path) else { return Vec::new() };
        let cutoff = now().saturating_sub(self.retention_days * 86_400);
        BufReader::new(file)
            .lines()
            .map_while(Result::ok)
            .filter_map(|line| parse_sample(&line))
            .filter(|sample| sample.timestamp >= cutoff)
            .collect()
    }

    pub fn set_retention_days(&mut self, days: u64) {
        self.retention_days = days.clamp(1, 7);
    }

    pub fn append(&self, sample: Sample) {
        if !self.enabled { return; }
        if let Some(parent) = self.path.parent() {
            if fs::create_dir_all(parent).is_err() { return; }
        }
        let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&self.path) else { return };
        let mut line = sample.timestamp.to_string();
        for value in sample.values { line.push_str(&format!("\t{value}")); }
        line.push('\n');
        if file.write_all(line.as_bytes()).is_err() { return; }
        self.prune();
    }

    fn prune(&self) {
        let samples = self.load();
        let Some(parent) = self.path.parent() else { return };
        let temp = parent.join("history.tsv.tmp");
        let Ok(mut file) = fs::File::create(&temp) else { return };
        for sample in samples {
            let mut line = sample.timestamp.to_string();
            for value in sample.values { line.push_str(&format!("\t{value}")); }
            line.push('\n');
            if file.write_all(line.as_bytes()).is_err() { return; }
        }
        drop(file);
        let _ = fs::rename(temp, &self.path);
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn parse_sample(line: &str) -> Option<Sample> {
    let mut fields = line.split('\t');
    let timestamp = fields.next()?.parse().ok()?;
    let mut values = [0.0; SERIES];
    for value in &mut values { *value = fields.next()?.parse().ok()?; }
    if fields.next().is_some() { return None; }
    Some(Sample { timestamp, values })
}

#[derive(Clone, Default)]
pub struct Ring {
    data: Vec<f32>,
    start: usize,
    cap: usize,
}

impl Ring {
    pub fn new(cap: usize) -> Self {
        Ring { data: Vec::with_capacity(cap), start: 0, cap: cap.max(2) }
    }

    pub fn push(&mut self, v: f32) {
        if self.data.len() < self.cap {
            self.data.push(v);
        } else {
            self.data[self.start] = v;
            self.start = (self.start + 1) % self.cap;
        }
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn last(&self) -> Option<f32> {
        if self.data.is_empty() {
            None
        } else if self.data.len() < self.cap {
            self.data.last().copied()
        } else {
            Some(self.data[(self.start + self.cap - 1) % self.cap])
        }
    }

    /// Oldest to newest.
    pub fn iter(&self) -> impl Iterator<Item = f32> + '_ {
        let (a, b) = self.data.split_at(self.start);
        b.iter().chain(a.iter()).copied()
    }

    /// The newest `n` samples, oldest first.
    pub fn tail(&self, n: usize) -> Vec<f32> {
        let skip = self.len().saturating_sub(n);
        self.iter().skip(skip).collect()
    }

    pub fn set_cap(&mut self, cap: usize) {
        let cap = cap.max(2);
        if cap == self.cap {
            return;
        }
        let keep = self.tail(cap);
        *self = Ring::new(cap);
        for v in keep {
            self.push(v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ring_wraps_and_resizes() {
        let mut r = Ring::new(3);
        for v in 1..=5 {
            r.push(v as f32);
        }
        assert_eq!(r.iter().collect::<Vec<_>>(), vec![3.0, 4.0, 5.0]);
        assert_eq!(r.last(), Some(5.0));
        r.set_cap(2);
        assert_eq!(r.iter().collect::<Vec<_>>(), vec![4.0, 5.0]);
        r.set_cap(4);
        r.push(6.0);
        assert_eq!(r.tail(2), vec![5.0, 6.0]);
    }
}
