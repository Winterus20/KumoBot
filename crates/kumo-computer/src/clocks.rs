//! Six-clocks latency telemetry sink for computer-use actions.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::Utc;
use serde::{Deserialize, Serialize};

/// How the computer-use driver was wired for a given action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DriverWiring {
    InProcess,
    NamedPipeRpc,
}

/// One JSONL record capturing the six-clocks latency breakdown for a single action.
///
/// Unmeasured phases MUST remain `None` (serialized as `null`), never coerced to `0`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SixClocksEntry {
    pub timestamp: String,
    pub bot_id: String,
    pub turn_id: Option<String>,
    pub action_id: String,
    pub tool_name: String,
    pub driver_wiring: DriverWiring,
    pub flight_mode: String,
    pub outcome: String,
    pub observe_ms: Option<u64>,
    pub transport_ms: Option<u64>,
    pub infer_ms: Option<u64>,
    pub dispatch_ms: Option<u64>,
    pub settle_ms: Option<u64>,
    pub feedback_ms: Option<u64>,
    pub approval_ms: Option<u64>,
    pub total_ms: Option<u64>,
}

/// Append-only daily JSONL sink for [`SixClocksEntry`] records.
#[derive(Debug, Clone)]
pub struct SixClocksSink {
    dir: PathBuf,
}

impl SixClocksSink {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Append one UTF-8 JSON line to `clocks-YYYY-MM-DD.jsonl`.
    ///
    /// Creates the target directory on demand and logs a warning on any I/O or
    /// serialization failure without panicking.
    pub fn record(&self, entry: &SixClocksEntry) {
        if let Err(err) = fs::create_dir_all(&self.dir) {
            tracing::warn!(
                dir = %self.dir.display(),
                error = %err,
                "failed to create six-clocks directory"
            );
            return;
        }

        let filename = format!("clocks-{}.jsonl", Utc::now().format("%Y-%m-%d"));
        let path = self.dir.join(filename);

        let line = match serde_json::to_string(entry) {
            Ok(json) => json,
            Err(err) => {
                tracing::warn!(error = %err, "failed to serialize six-clocks entry");
                return;
            }
        };

        let mut file = match OpenOptions::new().create(true).append(true).open(&path) {
            Ok(f) => f,
            Err(err) => {
                tracing::warn!(
                    path = %path.display(),
                    error = %err,
                    "failed to open six-clocks jsonl file"
                );
                return;
            }
        };

        if let Err(err) = writeln!(file, "{line}") {
            tracing::warn!(
                path = %path.display(),
                error = %err,
                "failed to append six-clocks entry"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn sample_entry() -> SixClocksEntry {
        SixClocksEntry {
            timestamp: "2026-12-15T15:00:00Z".to_string(),
            bot_id: "bot_1".to_string(),
            turn_id: Some("turn_42".to_string()),
            action_id: "act_1".to_string(),
            tool_name: "click".to_string(),
            driver_wiring: DriverWiring::NamedPipeRpc,
            flight_mode: "drive".to_string(),
            outcome: "ok".to_string(),
            observe_ms: Some(12),
            transport_ms: None,
            infer_ms: Some(340),
            dispatch_ms: Some(18),
            settle_ms: None,
            feedback_ms: None,
            approval_ms: Some(0),
            total_ms: Some(370),
        }
    }

    #[test]
    fn serializes_jsonl_and_preserves_nulls() {
        let dir = std::env::temp_dir().join(format!("kumo-clocks-test-{}", Uuid::new_v4()));
        let sink = SixClocksSink::new(&dir);
        assert_eq!(sink.dir(), dir.as_path());

        let entry = sample_entry();
        sink.record(&entry);
        sink.record(&entry);

        let filename = format!("clocks-{}.jsonl", Utc::now().format("%Y-%m-%d"));
        let content = fs::read_to_string(dir.join(&filename)).expect("jsonl file should exist");
        let lines: Vec<&str> = content.lines().collect();
        assert_eq!(lines.len(), 2);

        let parsed: serde_json::Value =
            serde_json::from_str(lines[0]).expect("line should be valid JSON");
        assert_eq!(parsed["driver_wiring"], "named_pipe_rpc");
        assert_eq!(parsed["flight_mode"], "drive");
        assert_eq!(parsed["observe_ms"], 12);
        assert!(parsed["transport_ms"].is_null());
        assert!(parsed["settle_ms"].is_null());
        assert!(parsed["feedback_ms"].is_null());
        assert_eq!(parsed["approval_ms"], 0);

        let roundtrip: SixClocksEntry =
            serde_json::from_str(lines[0]).expect("line should deserialize back");
        assert_eq!(roundtrip, entry);

        let _ = fs::remove_dir_all(&dir);
    }
}
