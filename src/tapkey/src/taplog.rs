use std::io::Write;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) static START: OnceLock<u64> = OnceLock::new();

static LOG_FILE: Mutex<Option<std::fs::File>> = Mutex::new(None);

fn unix_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

pub(crate) fn init() -> std::io::Result<()> {
    START.get_or_init(unix_ms);
    std::fs::create_dir_all("logs")?;
    let path = format!("logs/tapkey-{}.log", unix_ms());
    let file = std::fs::File::create(&path)?;
    *LOG_FILE.lock().unwrap() = Some(file);
    println!("log file: {path}");
    Ok(())
}

pub(crate) fn line(msg: String) {
    let t = START.get().map(|s| unix_ms().saturating_sub(*s)).unwrap_or(0);
    let text = format!("[{}ms] {msg}", t);
    println!("{text}");
    if let Some(file) = LOG_FILE.lock().unwrap().as_mut() {
        let _ = writeln!(file, "{text}");
        let _ = file.flush();
    }
}

#[macro_export]
macro_rules! log {
    ($($arg:tt)*) => { $crate::taplog::line(std::format!($($arg)*)) };
}
