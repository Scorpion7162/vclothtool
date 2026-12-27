//! Opt-in inclusive timings. Concurrent worker times overlap.
use std::{
    collections::BTreeMap,
    sync::{Mutex, OnceLock},
    time::Instant,
};
type Metrics = Mutex<BTreeMap<&'static str, (u64, u128)>>;
static STATS: OnceLock<Option<Metrics>> = OnceLock::new();
pub struct Span(&'static str, Option<Instant>);
pub fn span(name: &'static str) -> Span {
    Span(
        name,
        STATS
            .get_or_init(|| std::env::var_os("VCLOTH_PROFILE").map(|_| Metrics::default()))
            .as_ref()
            .map(|_| Instant::now()),
    )
}
impl Drop for Span {
    fn drop(&mut self) {
        if let Some(t) = self.1 {
            let ns = t.elapsed().as_nanos();
            if let Some(Some(m)) = STATS.get() {
                let mut stats = m.lock().unwrap_or_else(|e| e.into_inner());
                let row = stats.entry(self.0).or_default();
                row.0 += 1;
                row.1 += ns;
            }
        }
    }
}
pub struct Report;
impl Drop for Report {
    fn drop(&mut self) {
        if let Some(Some(m)) = STATS.get() {
            for (stage, (calls, ns)) in m.lock().unwrap_or_else(|e| e.into_inner()).iter() {
                eprintln!("profile {stage} {calls} {:.3} ms", *ns as f64 / 1e6);
            }
        }
    }
}
