//! Pure tier selection and scheduling intent for ADR 0004.
//!
//! All observation times and deadlines are in the supplied clock's monotonic domain.
//! Callers serialize dispatch turns and deliver command and lifecycle events in receipt order.
//! On startup and resume, supply a fresh snapshot after the lifecycle signal. For idle admission,
//! supply current input, inhibitor and power reads together. Return requested reads through
//! `wake` with their deadline token and observation timestamps. Display-on notifications on an
//! unlocked console also need an input-tick read to detect a wake without Raw Input.
//!
//! The decision is policy intent. The caller owns Windows reads, input registration, sampler
//! scheduling, and mutation authorization and reconciliation under ADR 0005.

mod evidence;
mod model;
pub mod settings;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use crate::clock::Clock;
use crate::events::{DisplayState, PowerSource, UserPresence};

use self::evidence::{Idle, Load, LoadHistory};
pub use self::model::*;
use self::settings::Settings;

// ADR 0004 §5 requires bounded exponential recovery and leaves the timings open.
const SAMPLER_BACKOFF_THRESHOLD: u8 = 2;
const SAMPLER_BACKOFF_INITIAL: Millis = seconds(15);
const SAMPLER_BACKOFF_MAX: Millis = seconds(120);

#[derive(Default)]
struct SamplerRecovery {
    faults: u8,
    retry_at: Option<Millis>,
}

impl SamplerRecovery {
    fn record_fault(&mut self, now: Millis) {
        self.faults = self.faults.saturating_add(1);
        if self.faults >= SAMPLER_BACKOFF_THRESHOLD {
            let steps = self.faults - SAMPLER_BACKOFF_THRESHOLD;
            let delay = SAMPLER_BACKOFF_INITIAL
                .saturating_mul(2_u64.saturating_pow(u32::from(steps)))
                .min(SAMPLER_BACKOFF_MAX);
            self.retry_at = Some(now.saturating_add(delay));
        }
    }

    fn backing_off(&self, at: Millis) -> bool {
        self.retry_at.is_some_and(|retry| at < retry)
    }
}

#[derive(Clone, Copy)]
struct Override {
    target: Target,
    expires: Millis,
    failed: bool,
}

struct Lease {
    owner: u64,
    expires: Option<Millis>,
}

#[derive(Default)]
struct ApplyGuard {
    failures: u8,
    cooldown: Option<Millis>,
    tripped: bool,
    structural: bool,
}

impl ApplyGuard {
    fn blocked(&self, now: Millis) -> bool {
        self.tripped || self.structural || self.cooldown.is_some_and(|until| now < until)
    }

    fn reset(&mut self) {
        *self = Self {
            structural: self.structural,
            ..Self::default()
        };
    }
}

#[derive(Default)]
struct Frame {
    cause: Option<Cause>,
    control: Option<Cause>,
    wake: Option<(Millis, Cause, InputOrigin)>,
    local_wake: Option<(Millis, Cause, InputOrigin)>,
    tick_wake: Option<(Millis, InputOrigin)>,
    idle_read_since: Millis,
    power_read: bool,
    inhibitor_read: bool,
    input_read: bool,
    idle_recheck: bool,
    resume: bool,
    apply_context_changed: bool,
    apply: Option<(Millis, u64, ApplyOutcome)>,
}

impl Frame {
    fn wake(&mut self, at: Millis, cause: Cause, origin: InputOrigin) {
        let candidate = match origin {
            InputOrigin::ProbableLocal => &mut self.local_wake,
            InputOrigin::Unknown => &mut self.wake,
            InputOrigin::RemoteOrInjected => return,
        };
        if candidate.is_none_or(|(prior, _, _)| at >= prior) {
            *candidate = Some((at, cause, origin));
        }
    }
}

#[derive(Default)]
struct LifecycleState {
    phase: Lifecycle,
    boundary: Millis,
    resume_at: Option<Millis>,
    automatic_resume: bool,
    interactive_resume_seen: bool,
    stabilize_until: Option<Millis>,
}

impl LifecycleState {
    fn suspend(&mut self) {
        self.phase = Lifecycle::Suspended;
        self.resume_at = None;
        self.automatic_resume = false;
        self.interactive_resume_seen = false;
    }
}

#[derive(Default)]
struct IdleState {
    wake_floor: Millis,
    evidence_since: Millis,
    mouse: Option<(Millis, Millis, u32)>,
    admitted: bool,
    floor: Option<Millis>,
    retry_at: Option<Millis>,
    recheck_at: Option<Millis>,
}

impl IdleState {
    fn fence_wake(&mut self, at: Millis) {
        self.wake_floor = self.wake_floor.max(at);
        self.mouse = None;
    }

    fn invalidate_admission(&mut self) {
        self.admitted = false;
        self.retry_at = None;
        self.recheck_at = None;
    }
}

#[derive(Default)]
struct LeaseState {
    live: BTreeMap<u64, Lease>,
    last_id: Option<u64>,
    action_at: Option<Millis>,
    active_override: bool,
    handoff_until: Option<Millis>,
    shutdown_display_yield: bool,
}

impl LeaseState {
    fn clear_for_lifecycle(&mut self, shutdown: bool) {
        self.shutdown_display_yield =
            shutdown && (!self.live.is_empty() || self.handoff_until.is_some());
        self.live.clear();
        self.active_override = false;
        self.handoff_until = None;
    }

    fn start_handoff(&mut self, until: Millis) {
        self.active_override = false;
        self.handoff_until = Some(until);
    }
}

#[derive(Default)]
struct ManualOverrideState {
    current: Option<Override>,
    command_at: Option<Millis>,
}

impl ManualOverrideState {
    fn clear_at(&mut self, at: Millis) {
        self.current = None;
        self.command_at = Some(at);
    }
}

#[derive(Default)]
struct LoadState {
    history: LoadHistory,
    recovery: SamplerRecovery,
    generation: u64,
    since: Millis,
    drowsy_at: Option<Millis>,
    flap_count: u32,
}

impl LoadState {
    fn invalidate(&mut self) {
        self.history = LoadHistory::default();
        self.generation += 1;
    }

    fn expire_through(&mut self, through: Millis, now: Millis) {
        if self.history.expire(through) {
            self.recovery.record_fault(now);
        }
    }
}

#[derive(Default)]
struct EvaluationState {
    effective: Option<Effective>,
    now: Millis,
    compute_generation: u64,
    reported_apply: Option<u64>,
    next_deadline: Option<Deadline>,
    deadline_generation: u64,
}

impl EvaluationState {
    fn acknowledge_deadline(&mut self, now: Millis, deadline: Deadline) -> bool {
        if self.next_deadline != Some(deadline) || now < deadline.at {
            return false;
        }
        self.next_deadline = None;
        true
    }

    fn cancel_deadline(&mut self, purpose: DeadlinePurpose) {
        if self.next_deadline.is_some_and(|due| due.purpose == purpose) {
            self.next_deadline = None;
        }
    }

    fn schedule(&mut self, next: Option<(Millis, DeadlinePurpose)>) {
        if self
            .next_deadline
            .map(|deadline| (deadline.at, deadline.purpose))
            != next
        {
            self.deadline_generation += 1;
            self.next_deadline = next.map(|(at, purpose)| Deadline {
                at,
                generation: self.deadline_generation,
                purpose,
            });
        }
    }
}

#[derive(Default)]
pub struct Machine {
    settings: Settings,
    context: Context,
    gate: Slot<Gate>,
    lifecycle: LifecycleState,
    idle_state: IdleState,
    idle: Idle,
    manual: ManualOverrideState,
    leases: LeaseState,
    load: LoadState,
    apply: ApplyGuard,
    evaluation: EvaluationState,
}

impl Machine {
    pub fn new(settings: Settings) -> Self {
        Self {
            settings,
            ..Self::default()
        }
    }

    /// Coalesce related observations before selecting one effective state.
    pub fn observe(&mut self, clock: &impl Clock, observations: &[Observation<'_>]) -> Decision {
        self.evaluate(clock.now_monotonic_ms(), observations, None)
    }

    /// Acknowledge the current one-shot if due. Discard reads from a replaced callback.
    pub fn wake(
        &mut self,
        clock: &impl Clock,
        deadline: Deadline,
        observations: &[Observation<'_>],
    ) -> Option<Decision> {
        let now = clock.now_monotonic_ms();
        if !self.evaluation.acknowledge_deadline(now, deadline) {
            return None;
        }
        if deadline.purpose == DeadlinePurpose::IdleRead {
            self.idle_state.recheck_at = None;
            self.idle_state.retry_at = None;
        }
        let idle_read_since =
            (deadline.purpose == DeadlinePurpose::IdleRead).then_some(deadline.at);
        Some(self.evaluate(now, observations, idle_read_since))
    }

    fn evaluate(
        &mut self,
        now: Millis,
        observations: &[Observation<'_>],
        idle_read_since: Option<Millis>,
    ) -> Decision {
        let now = now.max(self.evaluation.now);
        let before = self.evaluation.effective;
        let previous_load_generation = self.load.generation;
        let old_threshold = self.threshold();
        let mut frame = Frame {
            idle_read_since: idle_read_since
                .unwrap_or(self.evaluation.now)
                .max(self.idle_state.evidence_since),
            ..Frame::default()
        };
        for &Observation { at, signal } in observations {
            if at <= now
                && at >= self.lifecycle.boundary
                && self.lifecycle.phase != Lifecycle::Shutdown
            {
                if idle_read_since.is_some_and(|since| at < since)
                    && matches!(
                        signal,
                        Signal::InputTick(_) | Signal::Power(_) | Signal::AwayInhibited(_)
                    )
                {
                    continue;
                }
                self.expire(at.max(self.evaluation.now), &mut frame);
                self.ingest(at, now, signal, &mut frame);
            }
        }
        self.expire(now, &mut frame);
        self.load.expire_through(now, now);
        let threshold = self.threshold();
        if before.is_some() && old_threshold != threshold {
            self.invalidate_idle();
            self.idle_state.floor = threshold
                .filter(|&value| !frame.resume && old_threshold.is_none_or(|old| value < old))
                .map(|_| now.saturating_add(seconds(self.settings.values().acdc_grace_sec)));
        }
        self.handle_wake(now, &mut frame);

        let (mut tier, mut cause) = self.select(now, threshold, &frame);
        if let Some((at, generation, outcome)) = frame.apply
            && at >= self.evaluation.now
            && generation == self.evaluation.compute_generation
            && self.evaluation.reported_apply != Some(generation)
            && !frame.apply_context_changed
            && before.is_some_and(|state| state.tier == Tier::Drowsy)
            && tier != Tier::Active
            && self.context.access.value == SessionAccess::Authorized
        {
            self.evaluation.reported_apply = Some(generation);
            self.apply_outcome(now, outcome, &mut frame);
            if !matches!(outcome, ApplyOutcome::Verified) && tier == Tier::Drowsy {
                (tier, cause) = (Tier::Away, Cause::ApplyFailed);
            }
        }
        self.track_tier(now, tier, cause);
        let effective = self.effective_state(tier, now);
        if effective.sampling == Sampling::Stopped
            && before.is_some_and(|prior| prior.sampling != Sampling::Stopped)
            && self.load.generation == previous_load_generation
        {
            self.invalidate_load();
        }
        if self.load.generation != previous_load_generation {
            self.load.since = now;
        }

        let cause = if before.is_none()
            && self.lifecycle.phase == Lifecycle::Running
            && self.gate.value == Gate::Enabled
            && self.manual.current.is_none()
            && self.leases.live.is_empty()
        {
            match (effective.session_access, tier) {
                (SessionAccess::OtherLocalConsole, _) => Cause::StartupOtherSession,
                (_, Tier::Away) => Cause::StartupAway,
                _ => Cause::StartupActive,
            }
        } else {
            cause
        };
        let transition =
            (before != Some(effective) || frame.control.is_some()).then_some(Transition {
                at: now,
                from: before,
                to: effective,
                cause,
                origin: frame.wake.and_then(|(_, wake_cause, origin)| {
                    (cause == Cause::LocalInput && cause == wake_cause).then_some(origin)
                }),
            });

        // Display-only and sampler changes do not invalidate a required compute transaction.
        let intent_changed = before.is_none_or(|old| {
            (old.tier, old.lifecycle, old.gate, old.session_access)
                != (
                    effective.tier,
                    effective.lifecycle,
                    effective.gate,
                    effective.session_access,
                )
        });
        if intent_changed || frame.apply_context_changed {
            self.evaluation.compute_generation += 1;
        }

        self.evaluation.effective = Some(effective);
        self.evaluation.now = now;
        self.set_deadline(now, effective, threshold);
        Decision {
            effective,
            transition,
            next_deadline: self.evaluation.next_deadline,
            load_generation: self.load.generation,
            compute_generation: self.evaluation.compute_generation,
        }
    }

    fn ingest(&mut self, at: Millis, now: Millis, signal: Signal<'_>, frame: &mut Frame) {
        match signal {
            Signal::Suspend
            | Signal::ResumeAutomatic
            | Signal::ResumeInteractive
            | Signal::EndSession(true)
            | Signal::Quit => {
                if at >= self.evaluation.now {
                    self.lifecycle_event(at, signal, frame);
                }
            }
            Signal::Gate(gate) => {
                if self.gate.put(at, gate) {
                    frame.apply_context_changed = true;
                    if gate != Gate::Enabled {
                        self.manual.clear_at(at);
                    }
                    self.invalidate_load();
                    self.fence_idle(at, frame);
                    frame.control = Some(match gate {
                        Gate::Disabled => Cause::PolicyDisabled,
                        Gate::Paused => Cause::PolicyPaused,
                        Gate::Enabled => Cause::PolicyEnabled,
                    });
                }
            }
            Signal::QueryEndSession | Signal::EndSession(false) => {}
            _ if self.lifecycle.phase == Lifecycle::Suspended => {}
            Signal::Lock(value) => {
                let previous = self.context.locked.value;
                if self.context.locked.put(at, value) {
                    self.idle_state.fence_wake(at);
                    self.fence_idle(at, frame);
                    if value == Some(false)
                        && self.leases.live.is_empty()
                        && (!self.lifecycle.automatic_resume || previous.is_some())
                    {
                        frame.wake(at, Cause::SessionUnlocked, InputOrigin::Unknown);
                    } else {
                        frame.cause = Some(if value == Some(true) {
                            Cause::SessionLocked
                        } else {
                            Cause::ContextChanged
                        });
                    }
                }
            }
            Signal::LocalConsole(value) => {
                let previous = self.context.local.value;
                if self.context.local.put(at, value) {
                    self.idle_state.fence_wake(at);
                    self.fence_idle(at, frame);
                    if value == Some(true)
                        && self.leases.live.is_empty()
                        && (!self.lifecycle.automatic_resume || previous.is_some())
                    {
                        frame.wake(at, Cause::ConsoleConnected, InputOrigin::Unknown);
                    } else {
                        frame.cause = Some(Cause::ConsoleDisconnected);
                    }
                }
            }
            Signal::Rdp(value) => {
                if self.context.rdp.put(at, value) {
                    self.idle_state.fence_wake(at);
                    self.fence_idle(at, frame);
                    self.invalidate_load();
                    frame.cause = Some(match value {
                        Some(true) => Cause::RemoteConnected,
                        Some(false) => Cause::RemoteDisconnected,
                        None => Cause::StaleEvidence,
                    });
                }
            }
            Signal::SessionAccess(value) => {
                if self.context.access.put(at, value) {
                    self.apply = ApplyGuard::default();
                    self.invalidate_load();
                    self.fence_idle(at, frame);
                    frame.apply_context_changed = true;
                    frame.cause = Some(Cause::ContextChanged);
                }
            }
            Signal::Presence(value) => {
                if self.context.presence.put(at, value) {
                    if value == Some(UserPresence::Present) {
                        frame.wake(at, Cause::UserPresent, InputOrigin::Unknown);
                    } else {
                        if value == Some(UserPresence::Inactive) {
                            frame.idle_recheck = true;
                            self.idle_state.retry_at = None;
                        }
                        frame.cause = Some(Cause::ContextChanged);
                    }
                }
            }
            Signal::Display(value) => {
                if self.context.display.put(at, value) {
                    if value == Some(DisplayState::Off) {
                        frame.idle_recheck = true;
                        self.idle_state.retry_at = None;
                    }
                    frame.cause = Some(Cause::DisplayChanged);
                }
            }
            Signal::AwayInhibited(value) => {
                let current = at >= frame.idle_read_since;
                frame.inhibitor_read |= current && self.context.inhibited.accepts(at);
                if self.context.inhibited.put(at, value)
                    && value == Some(false)
                    && at >= self.idle_state.evidence_since
                {
                    frame.idle_recheck = true;
                    self.idle_state.retry_at = None;
                }
            }
            Signal::InputTick(value)
                if at >= self.idle_state.evidence_since && self.idle.accepts(at) =>
            {
                frame.input_read |= at >= frame.idle_read_since;
                if let Some(origin) = self.idle.observe(
                    at,
                    value,
                    self.lifecycle.resume_at,
                    !self.leases.live.is_empty(),
                ) && origin != InputOrigin::RemoteOrInjected
                    && (origin == InputOrigin::ProbableLocal
                        || frame
                            .tick_wake
                            .is_none_or(|(_, prior)| prior != InputOrigin::ProbableLocal))
                {
                    frame.tick_wake = Some((at, origin));
                }
                if !self.idle.valid {
                    self.invalidate_idle();
                }
            }
            Signal::InputPulse(InputOrigin::ProbableLocal) => {
                frame.wake(at, Cause::LocalInput, InputOrigin::ProbableLocal);
            }
            Signal::LocalMouseMotion(counts) => self.mouse_motion(at, counts, frame),
            Signal::Power(value) => {
                frame.power_read |= at >= frame.idle_read_since && self.context.power.accepts(at);
                let prior = self.context.power.value;
                if self.context.power.put(at, value) {
                    let identity =
                        |power: Option<PowerContext>| power.map(|p| (p.plan, p.overlay, p.source));
                    if identity(prior) != identity(value) {
                        self.apply = ApplyGuard::default();
                        self.invalidate_load();
                        frame.apply_context_changed = true;
                    }
                    frame.cause = Some(Cause::PowerChanged);
                }
            }
            Signal::Settings(settings)
                if at >= self.evaluation.now && settings != self.settings =>
            {
                self.settings = settings;
                self.apply = ApplyGuard::default();
                self.invalidate_load();
                self.invalidate_idle();
                frame.apply_context_changed = true;
                frame.cause = Some(Cause::ContextChanged);
            }
            Signal::Force(_) | Signal::ReleaseOverride => self.override_command(at, signal, frame),
            Signal::Lease(action) => self.lease_command(at, now, action, frame),
            Signal::Load {
                generation,
                interval,
                cores,
            } => self.observe_load(at, now, generation, interval, cores),
            Signal::Apply {
                generation,
                outcome,
            } if generation == self.evaluation.compute_generation => {
                if frame.apply.is_none_or(|(prior, _, _)| at > prior) {
                    frame.apply = Some((at, generation, outcome));
                }
            }
            Signal::ApplyContextChanged if at >= self.evaluation.now => {
                self.apply = ApplyGuard::default();
                self.invalidate_load();
                frame.apply_context_changed = true;
                frame.cause = Some(Cause::ContextChanged);
            }
            Signal::Apply { .. }
            | Signal::Settings(_)
            | Signal::ApplyContextChanged
            | Signal::InputTick(_)
            | Signal::InputPulse(_) => {}
        }
    }

    fn threshold(&self) -> Option<Millis> {
        let settings = self.settings.values();
        let timeout = settings.away_idle_override_sec.or_else(|| {
            self.context
                .power
                .value
                .and_then(|power| match power.source {
                    PowerSource::Ac => power.ac_video_timeout_sec,
                    PowerSource::Dc | PowerSource::ShortTerm => power.dc_video_timeout_sec,
                })
        })?;
        (timeout != 0).then_some(seconds(timeout))
    }

    fn invalidate_idle(&mut self) {
        self.idle_state.invalidate_admission();
        self.evaluation.cancel_deadline(DeadlinePurpose::IdleRead);
    }

    fn fence_idle(&mut self, at: Millis, frame: &mut Frame) {
        // Cancel the request token and fence timestamped observations outside the callback.
        self.idle_state.evidence_since = self.idle_state.evidence_since.max(at);
        frame.idle_read_since = frame.idle_read_since.max(self.idle_state.evidence_since);
        frame.input_read = false;
        frame.power_read = false;
        frame.inhibitor_read = false;
        frame.tick_wake = None;
        frame.idle_recheck = false;
        self.invalidate_idle();
    }

    fn invalidate_load(&mut self) {
        self.load.invalidate();
        self.evaluation
            .cancel_deadline(DeadlinePurpose::LoadConfirmation);
    }

    fn lifecycle_event(&mut self, at: Millis, signal: Signal<'_>, frame: &mut Frame) {
        if matches!(signal, Signal::ResumeAutomatic) && self.lifecycle.resume_at.is_some()
            || matches!(signal, Signal::ResumeInteractive) && self.lifecycle.interactive_resume_seen
        {
            return;
        }
        // Automatic then interactive resume is one observation epoch. Retain the first resume
        // time for clamping, but discard its input and load baselines on the interactive signal.
        self.lifecycle.boundary = at;
        self.idle_state.wake_floor = at;
        let shutdown = matches!(signal, Signal::EndSession(true) | Signal::Quit);
        if !shutdown {
            self.context = Context::default();
        }
        self.idle = Idle::default();
        self.idle_state.floor = None;
        self.fence_idle(at, frame);
        self.invalidate_load();
        self.load.recovery = SamplerRecovery::default();
        self.manual.clear_at(at);
        self.leases.clear_for_lifecycle(shutdown);
        self.idle_state.mouse = None;
        self.load.flap_count = 0;
        self.load.drowsy_at = None;
        self.apply.reset();
        self.lifecycle.stabilize_until = None;
        self.evaluation.next_deadline = None;
        frame.wake = None;
        frame.local_wake = None;
        frame.apply = None;
        frame.apply_context_changed = true;
        match signal {
            Signal::Suspend => {
                self.lifecycle.suspend();
                frame.control = Some(Cause::Suspend);
            }
            Signal::EndSession(true) | Signal::Quit => {
                self.lifecycle.phase = Lifecycle::Shutdown;
                frame.control = Some(Cause::Shutdown);
            }
            Signal::ResumeAutomatic | Signal::ResumeInteractive => {
                self.lifecycle.phase = Lifecycle::Running;
                self.lifecycle.automatic_resume = matches!(signal, Signal::ResumeAutomatic);
                if self.lifecycle.automatic_resume {
                    self.lifecycle.resume_at = Some(at);
                    self.lifecycle.stabilize_until =
                        Some(at.saturating_add(self.settings.values().resume_stabilize_ms));
                } else {
                    self.lifecycle.resume_at.get_or_insert(at);
                    self.lifecycle.interactive_resume_seen = true;
                }
                frame.resume = true;
                frame.control = Some(Cause::Resume);
            }
            _ => unreachable!(),
        }
    }

    fn handle_wake(&mut self, now: Millis, frame: &mut Frame) {
        if !self.context.unlocked_local() {
            frame.wake = None;
            return;
        }
        let usable = |(at, cause, _): (Millis, Cause, InputOrigin)| {
            at >= self.idle_state.wake_floor
                && at >= self.evaluation.now
                && (self.evaluation.effective.is_some() || cause == Cause::LocalInput)
                && !(frame.resume
                    && matches!(cause, Cause::SessionUnlocked | Cause::ConsoleConnected))
        };
        frame.local_wake = frame.local_wake.filter(|&wake| usable(wake));
        frame.wake = frame.wake.filter(|&wake| usable(wake));
        if let Some((at, origin)) = frame.tick_wake
            && at >= self.idle_state.wake_floor
        {
            frame.wake(at, Cause::LocalInput, origin);
        }
        frame.wake = frame
            .local_wake
            .or_else(|| frame.wake.filter(|_| self.leases.live.is_empty()));
        let Some((at, _, origin)) = frame.wake else {
            return;
        };
        self.idle.reset(now);
        self.idle_state.floor = None;
        self.fence_idle(at, frame);
        self.lifecycle.automatic_resume = false;
        if origin == InputOrigin::ProbableLocal {
            self.lifecycle.stabilize_until = None;
            if !self.leases.live.is_empty() {
                self.leases.active_override = true;
            }
        }
    }

    fn mouse_motion(&mut self, at: Millis, counts: u32, frame: &mut Frame) {
        if counts == 0
            || at < self.idle_state.wake_floor
            || at < self.evaluation.now
            || !self.context.unlocked_local()
            || self
                .idle_state
                .mouse
                .is_some_and(|(_, latest, _)| at < latest)
        {
            return;
        }
        let p = self.settings.values();
        let (start, _, total) = self
            .idle_state
            .mouse
            .filter(|&(start, _, _)| at - start <= p.mouse_wake_window_ms)
            .unwrap_or((at, at, 0));
        let total = total.saturating_add(counts);
        self.idle_state.mouse = Some((start, at, total));
        if total >= p.mouse_wake_min_counts {
            self.idle_state.mouse = None;
            frame.wake(at, Cause::LocalInput, InputOrigin::ProbableLocal);
        }
    }

    fn expire(&mut self, now: Millis, frame: &mut Frame) {
        if self
            .manual
            .current
            .is_some_and(|manual| now >= manual.expires)
        {
            self.manual.current = None;
            self.invalidate_load();
            self.fence_idle(now, frame);
            frame.control = Some(Cause::OverrideExpired);
        }
        let previous_count = self.leases.live.len();
        self.leases
            .live
            .retain(|_, lease| lease.expires.is_none_or(|expiry| now < expiry));
        if self.leases.live.len() != previous_count {
            frame.control = Some(Cause::LeaseExpired);
            if self.leases.live.is_empty() {
                self.end_lease(now, frame);
            }
        }
        if self.leases.handoff_until.is_some_and(|until| now >= until) {
            self.leases.handoff_until = None;
            frame.cause = Some(Cause::LeaseHandoff);
        }
    }

    fn end_lease(&mut self, at: Millis, frame: &mut Frame) {
        self.leases
            .start_handoff(at.saturating_add(self.settings.values().lease_handoff_stabilize_ms));
        self.invalidate_load();
        self.fence_idle(at, frame);
    }

    fn lease_command(&mut self, at: Millis, now: Millis, action: LeaseAction, frame: &mut Frame) {
        if at < self.evaluation.now || self.leases.action_at.is_some_and(|prior| at < prior) {
            return;
        }
        self.leases.action_at = Some(at);
        let leased = !self.leases.live.is_empty();
        let expires = |ttl: Option<u32>| {
            at.saturating_add(seconds(
                ttl.unwrap_or(self.settings.values().remote_stream_lease_ttl_sec)
                    .clamp(60, 14_400),
            ))
        };
        let cause = match action {
            LeaseAction::Acquire(key, kind) => {
                if self.leases.last_id.is_some_and(|last| key.id <= last) {
                    return;
                }
                self.leases.last_id = Some(key.id);
                let expires = match kind {
                    LeaseKind::Bound => None,
                    LeaseKind::Unbound { ttl_sec } => Some(expires(ttl_sec)),
                };
                self.leases.live.insert(
                    key.id,
                    Lease {
                        owner: key.owner,
                        expires,
                    },
                );
                self.leases.handoff_until = None;
                self.invalidate_load();
                self.fence_idle(at, frame);
                Cause::LeaseAcquired
            }
            LeaseAction::Renew(key, ttl) => {
                let until = expires(ttl);
                if let Some(lease) = self
                    .leases
                    .live
                    .get_mut(&key.id)
                    .filter(|lease| lease.owner == key.owner)
                    && let Some(previous) = lease.expires
                {
                    lease.expires = Some(previous.max(until));
                }
                return;
            }
            LeaseAction::Release(key) | LeaseAction::ProcessExited(key) => {
                let process_exited = matches!(action, LeaseAction::ProcessExited(_));
                let authorized = self.leases.live.get(&key.id).is_some_and(|lease| {
                    lease.owner == key.owner && (!process_exited || lease.expires.is_none())
                });
                if !authorized {
                    return;
                }
                self.leases.live.remove(&key.id);
                if process_exited {
                    Cause::LeaseProcessExited
                } else {
                    Cause::LeaseReleased
                }
            }
            LeaseAction::ReleaseAll if leased => {
                self.leases.live.clear();
                Cause::LeaseReleased
            }
            LeaseAction::LocalTakeover
                if leased
                    && self.gate.value == Gate::Enabled
                    && self.context.access.value == SessionAccess::Authorized =>
            {
                self.leases.active_override = true;
                self.idle.reset(at);
                Cause::LeaseOverridden
            }
            _ => return,
        };
        if leased && self.leases.live.is_empty() {
            self.end_lease(now, frame);
        }
        frame.control = Some(cause);
    }

    fn override_command(&mut self, at: Millis, signal: Signal<'_>, frame: &mut Frame) {
        if at < self.evaluation.now
            || self.manual.command_at.is_some_and(|prior| at < prior)
            || self.gate.value != Gate::Enabled
        {
            return;
        }
        self.manual.command_at = Some(at);
        match signal {
            Signal::Force(target) => {
                // A fresh Drowsy request can retry a tripped breaker after cooldown.
                let blocked =
                    self.apply.structural || self.apply.cooldown.is_some_and(|until| at < until);
                self.manual.current = Some(Override {
                    target,
                    expires: at
                        .saturating_add(seconds(self.settings.values().manual_override_ttl_sec)),
                    failed: target == Target::Drowsy && blocked,
                });
                frame.control = Some(match target {
                    Target::Away => Cause::ForceAway,
                    Target::Drowsy => Cause::ForceDrowsy,
                });
            }
            Signal::ReleaseOverride if self.manual.current.take().is_some() => {
                frame.control = Some(Cause::OverrideReleased);
            }
            _ => return,
        }
        self.fence_idle(at, frame);
        self.invalidate_load();
    }

    fn observe_load(
        &mut self,
        at: Millis,
        now: Millis,
        generation: u64,
        interval: Millis,
        cores: Option<&[f64]>,
    ) {
        if generation != self.load.generation
            || at < self.load.since
            || self.load.recovery.backing_off(at)
            || self.load.history.at.is_some_and(|prior| at <= prior)
            || self
                .evaluation
                .effective
                .is_none_or(|state| state.sampling == Sampling::Stopped)
        {
            return;
        }
        // Count a lapse before a newer sample can replace the expired evidence.
        self.load.expire_through(at, now);
        if self.load.recovery.backing_off(now)
            || (self.load.drowsy_at.is_some() && self.load.history.fault.is_some())
        {
            return;
        }
        let expires = at.saturating_add(2 * interval.min(15_000) + 2_000);
        let p = self.settings.values();
        let load = cores
            .filter(|_| (1_000..=15_000).contains(&interval))
            .and_then(|cores| Load::from_cores(cores, p.busy_core_floor_pct));
        self.load
            .history
            .observe(at, expires, load, self.load.drowsy_at.is_some(), p);
        if load.is_none() {
            self.load.recovery.record_fault(now);
        }
    }

    fn apply_outcome(&mut self, now: Millis, outcome: ApplyOutcome, frame: &mut Frame) {
        match outcome {
            ApplyOutcome::Verified => {
                self.apply = ApplyGuard::default();
                return;
            }
            ApplyOutcome::RequiredStructuralFailure => self.apply.structural = true,
            ApplyOutcome::RequiredTransientFailure => {
                let p = self.settings.values();
                self.apply.failures = self.apply.failures.saturating_add(1);
                self.apply.cooldown = Some(now.saturating_add(seconds(p.apply_fail_cooldown_sec)));
                self.apply.tripped = self.apply.failures >= p.apply_fail_breaker_threshold;
            }
        }
        if let Some(manual) = &mut self.manual.current {
            manual.failed = true;
        }
        self.invalidate_load();
        frame.cause = Some(Cause::ApplyFailed);
    }

    fn select(&mut self, now: Millis, threshold: Option<Millis>, frame: &Frame) -> (Tier, Cause) {
        let context_cause = frame.cause.unwrap_or(Cause::ContextChanged);
        if self.lifecycle.phase != Lifecycle::Running {
            let cause = match self.lifecycle.phase {
                Lifecycle::Shutdown => Cause::Shutdown,
                _ => Cause::Suspend,
            };
            return (Tier::Active, cause);
        }
        if self.gate.value != Gate::Enabled {
            let cause = frame.control.unwrap_or(match self.gate.value {
                Gate::Paused => Cause::PolicyPaused,
                _ => Cause::PolicyDisabled,
            });
            return (Tier::Active, cause);
        }
        if self.context.access.value == SessionAccess::OtherLocalConsole {
            return (Tier::Active, Cause::OtherSession);
        }
        if self
            .lifecycle
            .stabilize_until
            .is_some_and(|until| now < until)
        {
            return (Tier::Active, Cause::Resume);
        }
        self.lifecycle.stabilize_until = None;

        let (tier, cause) = if let Some(manual) = self.manual.current {
            let can_force_drowsy = self.context.access.value == SessionAccess::Authorized
                && self.context.power.value.is_some()
                && !manual.failed
                && !self.apply.structural
                && self.apply.cooldown.is_none_or(|until| now >= until);
            match manual.target {
                Target::Away => (Tier::Away, Cause::ForceAway),
                Target::Drowsy if can_force_drowsy => (Tier::Drowsy, Cause::ForceDrowsy),
                Target::Drowsy if manual.failed || self.apply.structural => {
                    (Tier::Away, Cause::ApplyFailed)
                }
                Target::Drowsy => (Tier::Away, Cause::StaleEvidence),
            }
        } else if !self.leases.live.is_empty() {
            if self.leases.active_override {
                (
                    Tier::Active,
                    frame
                        .wake
                        .map_or(Cause::LeaseOverridden, |(_, cause, _)| cause),
                )
            } else {
                (Tier::Away, Cause::LeaseAcquired)
            }
        } else if let Some((_, cause, _)) = frame.wake {
            (Tier::Active, cause)
        } else {
            self.automatic(now, threshold, frame)
        };

        // Preserve the trigger for releases and lifecycle edges even when the selected tier
        // coincides with the old one. Guards still explain rejected manual commands.
        let cause = match frame.control {
            Some(Cause::ForceDrowsy) if tier != Tier::Drowsy => cause,
            Some(control) => control,
            None if cause == Cause::ContextChanged => context_cause,
            None => cause,
        };
        (tier, cause)
    }

    fn automatic(
        &mut self,
        now: Millis,
        threshold: Option<Millis>,
        frame: &Frame,
    ) -> (Tier, Cause) {
        let prior = self.evaluation.effective.map(|effective| effective.tier);
        let rdp = self.context.rdp.value;
        let unattended = if self.context.locked.value.is_none() {
            None
        } else if self.context.locked.value == Some(true) {
            Some(Cause::SessionLocked)
        } else if self.context.local.value == Some(false) {
            Some(Cause::ConsoleDisconnected)
        } else if rdp == Some(true) {
            // A remote connection does not prove the physical console is empty.
            let maybe_local = self.context.local.value != Some(false)
                && !matches!(
                    self.context.presence.value,
                    Some(UserPresence::Absent | UserPresence::Inactive)
                );
            if maybe_local && !matches!(prior, Some(Tier::Away | Tier::Drowsy)) {
                return (Tier::Active, Cause::RemoteConnected);
            }
            Some(Cause::RemoteConnected)
        } else if self.lifecycle.automatic_resume
            && self.context.unlocked_local()
            && matches!(
                self.context.presence.value,
                Some(UserPresence::Absent | UserPresence::Inactive)
            )
        {
            Some(Cause::Resume)
        } else {
            self.idle_away(now, threshold, frame)
                .then_some(Cause::IdleTimeout)
        };

        let Some(away_cause) = unattended else {
            if frame.cause == Some(Cause::LeaseHandoff) {
                return (Tier::Active, Cause::LeaseHandoff);
            }
            let cause = match (self.context.unlocked_local(), threshold, frame.cause) {
                (true, None, _) => Cause::IdleNever,
                (_, _, Some(cause)) => cause,
                _ => Cause::StaleEvidence,
            };
            return (Tier::Active, cause);
        };
        if rdp == Some(true) {
            return (Tier::Away, Cause::RemoteConnected);
        }
        if self.context.access.value != SessionAccess::Authorized
            || rdp.is_none()
            || self.context.local.value.is_none()
            || self.context.power.value.is_none()
            || (self.context.unlocked_local() && self.context.presence.value.is_none())
        {
            return (Tier::Away, Cause::StaleEvidence);
        }
        if self.apply.blocked(now) {
            return (Tier::Away, Cause::ApplyFailed);
        }

        if let Some(entered) = self.load.drowsy_at {
            if !self.load.history.expires.is_some_and(|expiry| now < expiry) {
                return (
                    Tier::Away,
                    self.load.history.fault.unwrap_or(Cause::StaleEvidence),
                );
            }
            if self.load.history.busy_samples >= self.settings.values().load_exit_confirm_samples {
                let stay = now.saturating_sub(entered);
                if stay >= seconds(self.settings.values().drowsy_stable_stay_sec) {
                    self.load.flap_count = 0;
                } else if stay < seconds(self.settings.values().drowsy_short_stay_sec) {
                    self.load.flap_count = self.load.flap_count.saturating_add(1);
                }
                return (Tier::Away, Cause::SustainedLoad);
            }
            return (Tier::Drowsy, Cause::ContextChanged);
        }

        let dwell_complete = self
            .load
            .history
            .quiet_since
            .zip(self.load.history.at)
            .is_some_and(|(start, latest)| latest.saturating_sub(start) >= self.dwell());
        if prior == Some(Tier::Away)
            && dwell_complete
            && self.load.history.expires.is_some_and(|expiry| now < expiry)
            && !self.load.recovery.backing_off(now)
        {
            return (Tier::Drowsy, Cause::LowLoad);
        }

        let cause = match frame.cause {
            _ if away_cause == Cause::Resume => Cause::Resume,
            Some(Cause::RemoteDisconnected | Cause::PowerChanged | Cause::LeaseHandoff) => {
                frame.cause.unwrap()
            }
            _ => self.load.history.fault.unwrap_or(away_cause),
        };
        (Tier::Away, cause)
    }

    fn idle_away(&mut self, now: Millis, threshold: Option<Millis>, frame: &Frame) -> bool {
        let Some(threshold) = threshold else {
            return false;
        };
        if !self.context.unlocked_local()
            || self.idle.age(now) < threshold
            || self.idle_state.floor.is_some_and(|floor| now < floor)
        {
            return false;
        }
        if self.idle_state.admitted
            && self.context.inhibited.value == Some(false)
            && self.idle.valid
        {
            return true;
        }
        self.idle_state.admitted = false;
        if self.idle_state.retry_at.is_some_and(|retry| now < retry) {
            return false;
        }
        let refreshed = frame.input_read
            && frame.inhibitor_read
            && (frame.power_read || self.settings.values().away_idle_override_sec.is_some());
        if refreshed {
            self.idle_state.recheck_at = None;
        } else if let Some(pending) = self
            .evaluation
            .next_deadline
            .filter(|due| due.purpose == DeadlinePurpose::IdleRead && due.at <= now)
        {
            // Another source advanced dispatch time while the idle read was outstanding.
            self.idle_state.recheck_at = Some(pending.at);
            return false;
        } else if frame.idle_recheck {
            self.idle_state.recheck_at = Some(now);
        }
        if refreshed && self.idle.valid && self.context.inhibited.value == Some(false) {
            if self.evaluation.effective.is_none()
                && self.context.display.value != Some(DisplayState::Off)
            {
                self.idle_state.floor =
                    Some(now.saturating_add(seconds(self.settings.values().acdc_grace_sec)));
                return false;
            }
            self.idle_state.admitted = true;
            return true;
        }
        self.idle_state.retry_at = Some(now.saturating_add(threshold.max(60_000)));
        false
    }

    fn dwell(&self) -> Millis {
        let p = self.settings.values();
        let base = seconds(p.drowsy_dwell_sec);
        let cap = seconds(p.drowsy_backoff_max_sec).max(base);
        base.saturating_mul(1 << self.load.flap_count.min(32))
            .min(cap)
    }

    fn track_tier(&mut self, now: Millis, tier: Tier, cause: Cause) {
        let prior = self.evaluation.effective.map(|state| state.tier);
        if tier == Tier::Active && prior != Some(Tier::Active) {
            self.load.flap_count = 0;
            self.apply.reset();
        }
        if tier == Tier::Drowsy && self.manual.current.is_none() {
            let entered = *self.load.drowsy_at.get_or_insert(now);
            if now.saturating_sub(entered) >= seconds(self.settings.values().drowsy_stable_stay_sec)
            {
                self.load.flap_count = 0;
                // A full healthy stay requalifies the sampler. A single good read or
                // completing the entry dwell can still be followed by another dropout.
                self.load.recovery = SamplerRecovery::default();
            }
        } else {
            self.load.drowsy_at = None;
        }
        if prior != Some(tier) && tier != Tier::Drowsy {
            let busy_exit = cause == Cause::SustainedLoad;
            self.invalidate_load();
            self.load.history.busy = busy_exit;
            if tier == Tier::Active && cause != Cause::IdleNever {
                self.idle_state.admitted = false;
            }
        }
    }

    fn effective_state(&self, tier: Tier, now: Millis) -> Effective {
        let allowed = self.lifecycle.phase == Lifecycle::Running
            && self.gate.value == Gate::Enabled
            && self.lifecycle.stabilize_until.is_none();
        let leased = !self.leases.live.is_empty();
        let authorized = self.context.access.value == SessionAccess::Authorized;
        let sampling = if self.wants_load(tier, now) && !self.load.recovery.backing_off(now) {
            let p = self.settings.values();
            if let Some(at) = self
                .load
                .history
                .confirm_at
                .filter(|_| tier == Tier::Drowsy)
            {
                Sampling::Confirm { at }
            } else {
                let interval = match tier {
                    Tier::Drowsy => p.drowsy_sample_interval_sec,
                    _ if self.load.history.busy
                        && self.load.history.expires.is_none_or(|expiry| now < expiry) =>
                    {
                        (2 * p.away_sample_interval_sec).min(15)
                    }
                    _ => p.away_sample_interval_sec,
                };
                Sampling::Steady {
                    interval: seconds(interval),
                }
            }
        } else {
            Sampling::Stopped
        };
        let display = if leased
            || !authorized
            || self.context.local.value != Some(true)
            || self.context.rdp.value != Some(false)
            || self.leases.handoff_until.is_some()
            || self.leases.shutdown_display_yield
        {
            DisplayPolicy::Yielded
        } else if !allowed || self.manual.current.is_some() {
            DisplayPolicy::Held
        } else if tier == Tier::Active {
            DisplayPolicy::Baseline
        } else {
            let display_evidence = matches!(
                self.context.display.value,
                Some(DisplayState::Off | DisplayState::Dimmed)
            );
            let presence_evidence = matches!(
                self.context.presence.value,
                Some(UserPresence::Absent | UserPresence::Inactive)
            );
            DisplayPolicy::Away {
                monitor_off_eligible: self.settings.values().away_idle_override_sec.is_some()
                    || display_evidence
                    || presence_evidence,
            }
        };
        Effective {
            tier,
            lifecycle: self.lifecycle.phase,
            gate: self.gate.value,
            session_access: self.context.access.value,
            manual_override: self.manual.current.map(|manual| manual.target),
            live_leases: self.leases.live.len(),
            display,
            raw_input: allowed && tier != Tier::Active && self.context.unlocked_local(),
            sampling,
            throttles_stream: leased && tier == Tier::Drowsy && self.manual.current.is_some(),
        }
    }

    fn wants_load(&self, tier: Tier, now: Millis) -> bool {
        self.lifecycle.phase == Lifecycle::Running
            && self.gate.value == Gate::Enabled
            && self.lifecycle.stabilize_until.is_none()
            && self.context.access.value == SessionAccess::Authorized
            && self.leases.live.is_empty()
            && self.manual.current.is_none()
            && self.context.rdp.value == Some(false)
            && self.context.local.value.is_some()
            && self.context.power.value.is_some()
            && (!self.context.unlocked_local() || self.context.presence.value.is_some())
            && tier != Tier::Active
            && !self.apply.blocked(now)
    }

    fn set_deadline(&mut self, now: Millis, effective: Effective, threshold: Option<Millis>) {
        use DeadlinePurpose::{IdleRead, LoadConfirmation, Reconcile};
        let mut next = None;
        let mut consider = |candidate: Option<Millis>, purpose| {
            if let Some(at) = candidate.filter(|&at| at > now)
                && next.is_none_or(|(prior, _)| at <= prior)
            {
                next = Some((at, purpose));
            }
        };
        consider(
            self.leases
                .live
                .values()
                .filter_map(|lease| lease.expires)
                .min(),
            Reconcile,
        );
        if self.lifecycle.phase == Lifecycle::Running && self.gate.value == Gate::Enabled {
            consider(self.manual.current.map(|manual| manual.expires), Reconcile);
            if self.context.access.value != SessionAccess::OtherLocalConsole {
                consider(self.lifecycle.stabilize_until, Reconcile);
                consider(self.leases.handoff_until, Reconcile);
                if self.manual.current.is_none() && self.leases.live.is_empty() {
                    if effective.tier == Tier::Active && self.context.unlocked_local() {
                        consider(
                            threshold.map(|threshold| {
                                let due = now
                                    .saturating_add(threshold.saturating_sub(self.idle.age(now)));
                                due.max(self.idle_state.floor.unwrap_or(0))
                                    .max(self.idle_state.retry_at.unwrap_or(0))
                            }),
                            IdleRead,
                        );
                    }
                    if effective.tier == Tier::Away && !self.apply.tripped && !self.apply.structural
                    {
                        consider(self.apply.cooldown, Reconcile);
                    }
                    if effective.sampling != Sampling::Stopped {
                        consider(self.load.history.expires, Reconcile);
                        if let Sampling::Confirm { at } = effective.sampling {
                            consider(Some(at), LoadConfirmation);
                        }
                    } else if self.wants_load(effective.tier, now) {
                        consider(self.load.recovery.retry_at, Reconcile);
                    }
                }
            }
        }
        if effective.tier == Tier::Active
            && self.lifecycle.phase == Lifecycle::Running
            && self.gate.value == Gate::Enabled
            && self.manual.current.is_none()
            && self.leases.live.is_empty()
            && self.context.access.value != SessionAccess::OtherLocalConsole
            && self.context.unlocked_local()
            && threshold.is_some()
            && let Some(at) = self.idle_state.recheck_at
        {
            next = Some((at, IdleRead));
        }
        self.evaluation.schedule(next);
    }
}
