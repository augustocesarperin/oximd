use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct PhaseTiming {
    pub name: &'static str,
    pub millis: u128,
}

static ASKED_FOR: AtomicBool = AtomicBool::new(false);

pub fn show_phase_timings() {
    ASKED_FOR.store(true, Ordering::Relaxed);
}

pub fn phase_timings_are_shown() -> bool {
    static SET_OUTSIDE: LazyLock<bool> =
        LazyLock::new(|| std::env::var_os("OXIMD_PHASE_TIMINGS").is_some());
    ASKED_FOR.load(Ordering::Relaxed) || *SET_OUTSIDE
}
