//! Bounded ring buffer for metric history. Fixed memory, O(1) push.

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

    #[cfg(test)]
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
