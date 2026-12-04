//! ADR 0004 §4 settings and the same validation for every caller.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Parameters {
    pub away_idle_override_sec: Option<u32>,
    pub acdc_grace_sec: u32,
    pub resume_stabilize_ms: u64,
    pub lease_handoff_stabilize_ms: u64,
    pub mouse_wake_min_counts: u32,
    pub mouse_wake_window_ms: u64,
    pub drowsy_dwell_sec: u32,
    pub drowsy_short_stay_sec: u32,
    pub drowsy_backoff_max_sec: u32,
    pub drowsy_stable_stay_sec: u32,
    pub apply_fail_cooldown_sec: u32,
    pub apply_fail_breaker_threshold: u8,
    pub busy_core_floor_pct: u8,
    pub drowsy_enter_core_pct: u8,
    pub drowsy_enter_total_pct: u8,
    pub drowsy_enter_busy_cores: f64,
    pub drowsy_exit_core_pct: u8,
    pub drowsy_exit_total_pct: u8,
    pub drowsy_exit_busy_cores: f64,
    pub load_exit_confirm_samples: u8,
    pub drowsy_sample_interval_sec: u32,
    pub away_sample_interval_sec: u32,
    pub manual_override_ttl_sec: u32,
    pub remote_stream_lease_ttl_sec: u32,
}

impl Default for Parameters {
    fn default() -> Self {
        Self {
            away_idle_override_sec: None,
            acdc_grace_sec: 15,
            resume_stabilize_ms: 1_000,
            lease_handoff_stabilize_ms: 2_000,
            mouse_wake_min_counts: 6,
            mouse_wake_window_ms: 300,
            drowsy_dwell_sec: 120,
            drowsy_short_stay_sec: 30,
            drowsy_backoff_max_sec: 1_800,
            drowsy_stable_stay_sec: 300,
            apply_fail_cooldown_sec: 300,
            apply_fail_breaker_threshold: 3,
            busy_core_floor_pct: 10,
            drowsy_enter_core_pct: 25,
            drowsy_enter_total_pct: 10,
            drowsy_enter_busy_cores: 0.50,
            drowsy_exit_core_pct: 50,
            drowsy_exit_total_pct: 20,
            drowsy_exit_busy_cores: 0.80,
            load_exit_confirm_samples: 2,
            drowsy_sample_interval_sec: 2,
            away_sample_interval_sec: 5,
            manual_override_ttl_sec: 1_800,
            remote_stream_lease_ttl_sec: 1_800,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Settings(Parameters);

impl Settings {
    pub fn values(&self) -> &Parameters {
        &self.0
    }
}

impl TryFrom<Parameters> for Settings {
    type Error = &'static str;

    fn try_from(p: Parameters) -> Result<Self, Self::Error> {
        macro_rules! bounds {
            ($($field:ident in $min:literal ..= $max:literal),+ $(,)?) => {
                $(if !($min..=$max).contains(&p.$field) {
                    return Err(stringify!($field));
                })+
            };
        }
        bounds!(
            acdc_grace_sec in 5..=60,
            resume_stabilize_ms in 500..=3_000,
            lease_handoff_stabilize_ms in 500..=5_000,
            mouse_wake_min_counts in 4..=16,
            mouse_wake_window_ms in 100..=1_000,
            drowsy_dwell_sec in 30..=3_600,
            drowsy_short_stay_sec in 10..=120,
            drowsy_backoff_max_sec in 300..=7_200,
            drowsy_stable_stay_sec in 60..=1_800,
            apply_fail_cooldown_sec in 60..=1_800,
            apply_fail_breaker_threshold in 2..=5,
            busy_core_floor_pct in 5..=20,
            drowsy_enter_core_pct in 5..=50,
            drowsy_enter_total_pct in 2..=40,
            drowsy_enter_busy_cores in 0.10..=2.00,
            drowsy_exit_core_pct in 20..=95,
            drowsy_exit_total_pct in 5..=80,
            drowsy_exit_busy_cores in 0.30..=4.00,
            load_exit_confirm_samples in 1..=5,
            drowsy_sample_interval_sec in 1..=5,
            away_sample_interval_sec in 2..=15,
            manual_override_ttl_sec in 300..=14_400,
            remote_stream_lease_ttl_sec in 60..=14_400,
        );
        if p.away_idle_override_sec
            .is_some_and(|s| !(60..=7_200).contains(&s))
        {
            return Err("away_idle_override_sec");
        }
        if p.drowsy_exit_core_pct < p.drowsy_enter_core_pct + 10 {
            return Err("drowsy_exit_core_pct");
        }
        if p.drowsy_exit_total_pct < p.drowsy_enter_total_pct + 5 {
            return Err("drowsy_exit_total_pct");
        }
        if p.drowsy_exit_busy_cores + f64::EPSILON < p.drowsy_enter_busy_cores + 0.25 {
            return Err("drowsy_exit_busy_cores");
        }
        Ok(Self(p))
    }
}
