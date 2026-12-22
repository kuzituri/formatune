use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use formatune_core::{export_track_to_file, ExportError, ExportOptions};

#[derive(Clone)]
pub(crate) struct LoadedSource {
    pub file_name: String,
    pub data: Option<Vec<u8>>,
    pub libs: HashMap<String, Vec<u8>>,
}

#[derive(Default)]
pub(crate) struct ExportState {
    running: Arc<AtomicBool>,
    progress: Arc<AtomicU32>,
    cancelled: Arc<AtomicBool>,
    result: Arc<Mutex<Option<String>>>,
}

impl ExportState {
    pub fn start(&self, src: LoadedSource, output_path: PathBuf, opts: ExportOptions) -> bool {
        if self.running.load(Ordering::Acquire) {
            return false;
        }
        self.running.store(true, Ordering::Release);
        self.progress.store(0, Ordering::Release);
        self.cancelled.store(false, Ordering::Release);
        if let Ok(mut r) = self.result.lock() {
            *r = None;
        }

        let running = Arc::clone(&self.running);
        let prog = Arc::clone(&self.progress);
        let cancel = Arc::clone(&self.cancelled);
        let result_slot = Arc::clone(&self.result);

        std::thread::spawn(move || {
            let outcome = export_track_to_file(
                src.data.as_deref(),
                &src.file_name,
                &src.libs,
                &opts,
                &output_path,
                |p| {
                    prog.store(
                        (p.clamp(0.0, 1.0) * 1000.0).round() as u32,
                        Ordering::Relaxed,
                    );
                    !cancel.load(Ordering::Relaxed)
                },
            );
            let json = match outcome {
                Ok(r) => serde_json::json!({
                    "ok": true,
                    "path": output_path.display().to_string(),
                    "bytes": r.bytes_written,
                    "durationMs": r.duration_ms,
                })
                .to_string(),
                Err(ExportError::Cancelled) => {
                    serde_json::json!({"error": "Export cancelled"}).to_string()
                }
                Err(ExportError::Failed(e)) => serde_json::json!({"error": e}).to_string(),
            };
            if let Ok(mut guard) = result_slot.lock() {
                *guard = Some(json);
            }
            running.store(false, Ordering::Release);
        });
        true
    }

    pub fn poll(&self) -> (u32, bool, Option<String>) {
        let progress = self.progress.load(Ordering::Relaxed);
        let running = self.running.load(Ordering::Acquire);
        let result = self.result.lock().ok().and_then(|mut g| g.take());
        (progress, running, result)
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }
}
