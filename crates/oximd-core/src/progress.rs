use std::sync::OnceLock;

static LISTENER: OnceLock<fn(usize, usize)> = OnceLock::new();

pub fn listen_to_progress(listener: fn(done: usize, all: usize)) {
    LISTENER.get_or_init(|| listener);
}

pub fn tell_progress(done: usize, all: usize) {
    if let Some(listener) = LISTENER.get() {
        listener(done, all);
    }
}
