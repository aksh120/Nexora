use std::fs::OpenOptions;
use std::sync::mpsc::{sync_channel, SyncSender};
enum Event { Line(String), Flush(SyncSender<()>) }
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;
use log::{LevelFilter, Log, Metadata, Record};

pub struct NexoraLogger {
    writer: SyncSender<Event>,
    max_level: LevelFilter,
}

static LOGGER: Mutex<Option<&'static NexoraLogger>> = Mutex::new(None);

impl NexoraLogger {
    pub fn init(log_dir: &Path, max_level: LevelFilter) -> Result<(), crate::core::error::NexoraError> {
        std::fs::create_dir_all(log_dir)?;
        let log_path = log_dir.join("nexora.log");

        // Rotate or truncate if log exceeds 5MB
        if let Ok(metadata) = std::fs::metadata(&log_path) {
            if metadata.len() > 5 * 1024 * 1024 {
                let backup_path = log_dir.join("nexora.prev.log");
                let _ = std::fs::rename(&log_path, backup_path);
            }
        }

        let (writer, rx) = sync_channel(512);
        std::thread::Builder::new().name("nexora-log".into()).spawn(move || {
            let Ok(file) = OpenOptions::new().create(true).append(true).open(log_path) else { return };
            let mut file = std::io::BufWriter::new(file);
            loop {
                match rx.recv_timeout(std::time::Duration::from_secs(1)) {
                    Ok(Event::Line(line)) => { let _ = writeln!(file, "{line}"); }
                    Ok(Event::Flush(ack)) => { let _ = file.flush(); let _ = ack.try_send(()); }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => { let _ = file.flush(); }
                    Err(_) => break,
                }
            }
        })?;
        let logger = Box::leak(Box::new(NexoraLogger { writer, max_level }));

        log::set_logger(logger)
            .map(|()| log::set_max_level(max_level))
            .map_err(|e| crate::core::error::NexoraError::Other(e.to_string()))?;

        let mut lock = LOGGER.lock().unwrap();
        *lock = Some(logger);

        log::info!("====================================================");
        log::info!("NEXORA Browser Core Logging Initialized");
        log::info!("Version: {}", env!("CARGO_PKG_VERSION"));
        log::info!("Log Level: {}", max_level);
        log::info!("====================================================");

        Ok(())
    }
}

impl Log for NexoraLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= self.max_level
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }

        // Never persist interpolated page text, IPC payloads, URLs or paths.
        let message = record.args().as_str().unwrap_or("dynamic details omitted");
        let _ = self.writer.try_send(Event::Line(format!(
            "[{:?}] [{}] [{}:{}] {}", std::time::SystemTime::now(), record.level(),
            record.target(), record.line().unwrap_or(0), message)));
    }

    fn flush(&self) {
        let (ack, rx) = sync_channel(1);
        if self.writer.try_send(Event::Flush(ack)).is_ok() {
            let _ = rx.recv_timeout(std::time::Duration::from_millis(250));
        }
    }
}
