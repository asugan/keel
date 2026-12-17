//! `--verbose` notes, wgpu's log and panics caught in headless runs.

use crate::Config;

/// Writes `keel: MESSAGE` to stderr (the console in a browser) when the run
/// is verbose. The message is only built when it is shown.
pub(crate) fn note(config: &Config, message: impl FnOnce() -> String) {
    if !config.verbose {
        return;
    }
    let line = format!("keel: {}", message());
    #[cfg(not(target_arch = "wasm32"))]
    eprintln!("{line}");
    #[cfg(target_arch = "wasm32")]
    web_sys::console::log_1(&line.into());
}

/// Sends wgpu's log (through the `log` crate) to stderr when the run is
/// verbose or `KEEL_LOG` is set: warnings and errors by default, more with
/// `KEEL_LOG=info|debug|trace`. Does nothing if a logger is installed
/// already.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn init_log(config: &Config) {
    let level = match std::env::var("KEEL_LOG") {
        Ok(level) => level.parse().unwrap_or(log::LevelFilter::Warn),
        Err(_) if config.verbose => log::LevelFilter::Warn,
        Err(_) => return,
    };
    if log::set_logger(&StderrLog).is_ok() {
        log::set_max_level(level);
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct StderrLog;

#[cfg(not(target_arch = "wasm32"))]
impl log::Log for StderrLog {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= log::max_level()
    }

    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            eprintln!(
                "keel: {} {}: {}",
                record.level(),
                record.target(),
                record.args()
            );
        }
    }

    fn flush(&self) {}
}

/// Runs `f`, turning a panic into `Err("message (file:line:col)")` instead
/// of unwinding further. The panic is not printed. In a browser panics
/// abort, so this only calls `f`.
pub(crate) fn catch<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::cell::{Cell, RefCell};

        thread_local! {
            static CATCHING: Cell<bool> = const { Cell::new(false) };
            static CAUGHT: RefCell<Option<String>> = const { RefCell::new(None) };
        }
        static HOOK: std::sync::Once = std::sync::Once::new();
        HOOK.call_once(|| {
            let previous = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                if !CATCHING.with(Cell::get) {
                    return previous(info);
                }
                let payload = info.payload();
                let message = payload
                    .downcast_ref::<&str>()
                    .copied()
                    .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                    .unwrap_or("panic");
                let at = info.location().map_or_else(String::new, |l| {
                    format!(" ({}:{}:{})", l.file(), l.line(), l.column())
                });
                CAUGHT.with(|c| *c.borrow_mut() = Some(format!("{message}{at}")));
            }));
        });
        let was = CATCHING.with(|c| c.replace(true));
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
        CATCHING.with(|c| c.set(was));
        result.map_err(|_| {
            CAUGHT
                .with(|c| c.borrow_mut().take())
                .unwrap_or_else(|| "panic".into())
        })
    }
    #[cfg(target_arch = "wasm32")]
    {
        Ok(f())
    }
}
