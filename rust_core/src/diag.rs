use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

const MAX_LINES: usize = 300;

static LOG_LINES: OnceLock<Mutex<VecDeque<String>>> = OnceLock::new();
static LOG_EPOCH: OnceLock<Mutex<Instant>> = OnceLock::new();

fn lines_slot() -> &'static Mutex<VecDeque<String>> {
    LOG_LINES.get_or_init(|| Mutex::new(VecDeque::with_capacity(MAX_LINES)))
}

fn epoch_slot() -> &'static Mutex<Instant> {
    LOG_EPOCH.get_or_init(|| Mutex::new(Instant::now()))
}

pub fn reset_timer() {
    if let Ok(mut epoch) = epoch_slot().lock() {
        *epoch = Instant::now();
    }
}

pub fn log_line(tag: &str, msg: &str) {
    let elapsed_secs = epoch_slot()
        .lock()
        .map(|epoch| epoch.elapsed().as_secs_f64())
        .unwrap_or(0.0);
    let clean_msg = msg.replace(['\n', '\r'], " ");
    let entry = format!("[+{elapsed_secs:.3}s] {tag}: {clean_msg}");
    eprintln!("{entry}");
    if let Ok(mut buf) = lines_slot().lock() {
        while buf.len() >= MAX_LINES {
            buf.pop_front();
        }
        buf.push_back(entry);
    }
}

pub fn clear() {
    if let Ok(mut buf) = lines_slot().lock() {
        buf.clear();
    }
    reset_timer();
}

pub fn dump() -> String {
    match lines_slot().lock() {
        Ok(buf) => buf.iter().cloned().collect::<Vec<_>>().join("\n"),
        Err(_) => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diag_ring_buffer_records_caps_and_clears() {
        clear();
        assert_eq!(dump(), "");

        log_line("TEST", "hello\nworld");
        let text = dump();
        assert!(text.contains("] TEST: hello world"));

        for i in 0..350 {
            log_line("CAP", &format!("msg-{i}"));
        }
        let capped = dump();
        let count = capped.lines().count();
        assert_eq!(count, MAX_LINES);
        assert!(capped.contains("msg-349"));
        assert!(!capped.contains("msg-0\n"));

        clear();
        assert_eq!(dump(), "");
    }
}
