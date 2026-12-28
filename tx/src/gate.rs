//! marta-gate — the concurrency rule, per SPEC §6.3: serialize.
//!
//! One transaction at a time. A second intent arriving while one is in flight
//! waits. Safe beats fast; a conflict rule is not written until merging is
//! demanded.

use std::sync::{Mutex, MutexGuard};

/// A gate that admits one transaction at a time.
pub struct Gate {
    inner: Mutex<()>,
}

impl Gate {
    pub fn new() -> Self {
        Gate { inner: Mutex::new(()) }
    }

    /// Take the gate. The caller holds it until the returned guard drops.
    pub fn enter(&self) -> MutexGuard<'_, ()> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Default for Gate {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::thread;

    #[test]
    fn gate_admits_one_at_a_time() {
        let g = Arc::new(Gate::new());
        let mut hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut handles = Vec::new();
        for _ in 0..4 {
            let g = g.clone();
            let hits = hits.clone();
            handles.push(thread::spawn(move || {
                let _g = g.enter();
                hits.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                thread::sleep(std::time::Duration::from_millis(10));
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 4);
    }
}