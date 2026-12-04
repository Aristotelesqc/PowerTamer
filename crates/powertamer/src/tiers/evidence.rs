use super::model::{InputOrigin, InputTick, Millis};
use super::settings::Parameters;

#[derive(Default)]
pub(super) struct Idle {
    pub checked_at: Option<Millis>,
    pub valid: bool,
    tick: Option<InputTick>,
    anchor_at: Option<Millis>,
    anchor_age: Millis,
}

impl Idle {
    pub fn age(&self, now: Millis) -> Millis {
        self.anchor_age
            .saturating_add(now.saturating_sub(self.anchor_at.unwrap_or(now)))
    }

    pub fn reset(&mut self, at: Millis) {
        self.anchor_at = Some(at);
        self.anchor_age = 0;
    }

    pub fn observe(
        &mut self,
        at: Millis,
        value: Option<InputTick>,
        resume_at: Option<Millis>,
        leased: bool,
    ) -> Option<InputOrigin> {
        if self.checked_at.is_some_and(|previous| at < previous) {
            return None;
        }
        self.checked_at = Some(at);
        let Some(value) = value else {
            self.valid = false;
            self.reset(at);
            return None;
        };

        if self
            .tick
            .is_some_and(|previous| value.uptime < previous.uptime)
        {
            self.valid = false;
            self.reset(at);
            return None;
        }

        let age = Millis::from((value.uptime as u32).wrapping_sub(value.last_input_tick));
        if age > value.uptime {
            self.valid = false;
            self.reset(at);
            return None;
        }
        let changed = self
            .tick
            .is_some_and(|prior| prior.last_input_tick != value.last_input_tick);
        let first = self.tick.replace(value).is_none();
        if first && self.anchor_at.is_none() {
            self.reset(at);
            // A first read after a full wrap cannot identify the last input's epoch.
            let trustworthy = value.uptime <= Millis::from(u32::MAX)
                && value.origin != InputOrigin::RemoteOrInjected
                && (!leased || value.origin == InputOrigin::ProbableLocal);
            if trustworthy {
                self.anchor_age =
                    resume_at.map_or(age, |resume| age.min(at.saturating_sub(resume)));
            }
        }
        // Repeated low bits keep the 64-bit anchor. A changed tick only resets it
        // if the machine accepts the origin, session and lease context as a wake.
        self.valid = true;
        changed.then_some(value.origin)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Load {
    max: f64,
    total: f64,
    busy: f64,
}

impl Load {
    pub fn from_cores(cores: &[f64], floor: u8) -> Option<Self> {
        if cores.is_empty() {
            return None;
        }
        let mut max: f64 = 0.0;
        let mut sum = 0.0;
        let mut busy = 0.0;
        for &core in cores {
            if !core.is_finite() {
                return None;
            }
            let core = core.clamp(0.0, 100.0);
            max = max.max(core);
            sum += core;
            if core > f64::from(floor) {
                busy += core / 100.0;
            }
        }
        Some(Self {
            max,
            total: sum / cores.len() as f64,
            busy,
        })
    }

    pub fn quiet(self, p: &Parameters) -> bool {
        self.max <= f64::from(p.drowsy_enter_core_pct)
            && self.total <= f64::from(p.drowsy_enter_total_pct)
            && self.busy <= p.drowsy_enter_busy_cores
    }

    pub fn busy(self, p: &Parameters) -> bool {
        self.max >= f64::from(p.drowsy_exit_core_pct)
            || self.total >= f64::from(p.drowsy_exit_total_pct)
            || self.busy >= p.drowsy_exit_busy_cores
    }
}

#[derive(Default)]
pub(super) struct LoadHistory {
    pub at: Option<Millis>,
    pub expires: Option<Millis>,
    pub quiet_since: Option<Millis>,
    pub confirm_at: Option<Millis>,
    pub busy_samples: u8,
    pub busy: bool,
}

impl LoadHistory {
    pub fn observe(
        &mut self,
        at: Millis,
        valid_until: Millis,
        load: Option<Load>,
        drowsy: bool,
        p: &Parameters,
    ) {
        // Only strictly newer samples contribute to dwell or confirmation.
        if self.at.is_some_and(|prior| at <= prior) {
            return;
        }
        if self.expires.is_none_or(|expires| at >= expires) {
            *self = Self::default();
        }
        self.at = Some(at);
        self.expires = load.map(|_| valid_until);
        self.busy = load.is_some_and(|load| load.busy(p));
        match self.busy {
            true if drowsy => {
                if self.confirm_at.is_none_or(|due| at >= due) {
                    self.busy_samples = self.busy_samples.saturating_add(1);
                    self.confirm_at = Some(at.saturating_add(1_000));
                }
            }
            _ => {
                self.busy_samples = 0;
                self.confirm_at = None;
            }
        }
        if load.is_some_and(|load| load.quiet(p)) {
            self.quiet_since.get_or_insert(at);
        } else {
            self.quiet_since = None;
        }
    }
}
