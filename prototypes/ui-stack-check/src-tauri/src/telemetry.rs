use serde::Serialize;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::ipc::Channel;

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TelemetryTier {
    Active,
    Away,
    Drowsy,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TelemetrySample {
    pub seq: u64,
    pub timestamp_ms: u64,
    pub cpu_watts: f64,
    pub gpu_watts: f64,
    pub tier: TelemetryTier,
}

pub struct TelemetryState {
    pub paused: Arc<AtomicBool>,
    generation: Arc<AtomicU64>,
}

impl TelemetryState {
    pub fn new() -> Self {
        Self {
            paused: Arc::new(AtomicBool::new(false)),
            generation: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn start_stream(&self, channel: Channel<TelemetrySample>) {
        let my_gen = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let gen_ref = Arc::clone(&self.generation);
        let paused_ref = Arc::clone(&self.paused);

        std::thread::spawn(move || {
            let mut seq = 0_u64;
            loop {
                if gen_ref.load(Ordering::SeqCst) != my_gen {
                    break;
                }

                if !paused_ref.load(Ordering::Relaxed) {
                    seq += 1;
                    let timestamp_ms = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|d| d.as_millis() as u64)
                        .unwrap_or(0);

                    let phase = seq as f64;
                    let cpu_watts = ((18.5 + (phase * 0.45).sin() * 6.5) * 10.0).round() / 10.0;
                    let gpu_watts = ((11.0 + (phase * 0.30).cos() * 4.5) * 10.0).round() / 10.0;
                    let tier = match (seq / 10) % 3 {
                        0 => TelemetryTier::Active,
                        1 => TelemetryTier::Away,
                        _ => TelemetryTier::Drowsy,
                    };

                    let sample = TelemetrySample {
                        seq,
                        timestamp_ms,
                        cpu_watts,
                        gpu_watts,
                        tier,
                    };

                    if channel.send(sample).is_err() {
                        break;
                    }
                }

                std::thread::sleep(Duration::from_secs(1));
            }
        });
    }
}
