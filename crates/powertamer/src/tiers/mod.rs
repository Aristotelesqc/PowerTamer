//! Pure tier selection and scheduling intent for ADR 0004.
//!
//! All observation times and deadlines are in the supplied clock's monotonic domain.
//! Callers serialize dispatch turns and deliver command and lifecycle events in receipt order.
//! On startup and resume, supply a fresh snapshot after the lifecycle signal. For idle admission,
//! supply current input, inhibitor and power reads together. Display-on notifications on an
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
pub struct Machine {
    settings: Settings,
    context: Context,
    gate: Slot<Gate>,
    lifecycle: Lifecycle,
    boundary: Millis,
    resume_at: Option<Millis>,
    automatic_resume: bool,
    interactive_resume_seen: bool,
    stabilize: Option<Millis>,
    wake_floor: Millis,
    idle: Idle,
    mouse: Option<(Millis, Millis, u32)>,
    idle_admitted: bool,
    idle_floor: Option<Millis>,
    idle_retry: Option<Millis>,
    idle_recheck_at: Option<Millis>,
    manual: Option<Override>,
    manual_at: Option<Millis>,
    leases: BTreeMap<u64, Lease>,
    last_lease_id: Option<u64>,
    lease_action_at: Option<Millis>,
    leased_active: bool,
    handoff_until: Option<Millis>,
    shutdown_display_yield: bool,
    load: LoadHistory,
    load_generation: u64,
    load_since: Millis,
    drowsy_at: Option<Millis>,
    flap_count: u32,
    apply: ApplyGuard,
    effective: Option<Effective>,
    now: Millis,
    compute_generation: u64,
    reported_apply: Option<u64>,
    next_deadline: Option<Deadline>,
    deadline_generation: u64,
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
        self.evaluate(clock.now_monotonic_ms(), observations)
    }

    /// Acknowledge the current one-shot if due. Discard reads from a replaced callback.
    pub fn wake(
        &mut self,
        clock: &impl Clock,
        deadline: Deadline,
        observations: &[Observation<'_>],
    ) -> Option<Decision> {
        let now = clock.now_monotonic_ms();
        if self.next_deadline != Some(deadline) || now < deadline.at {
            return None;
        }
        self.next_deadline = None;
        if deadline.purpose == DeadlinePurpose::IdleRead {
            self.idle_recheck_at = None;
            self.idle_retry = None;
        }
        Some(self.evaluate(now, observations))
    }

    fn evaluate(&mut self, now: Millis, observations: &[Observation<'_>]) -> Decision {
        let now = now.max(self.now);
        let before = self.effective;
        let previous_load_generation = self.load_generation;
        let old_threshold = self.threshold();
        let mut frame = Frame::default();
        for &Observation { at, signal } in observations {
            if at <= now && at >= self.boundary && self.lifecycle != Lifecycle::Shutdown {
                self.expire(at.max(self.now), &mut frame);
                self.ingest(at, now, signal, &mut frame);
            }
        }
        self.expire(now, &mut frame);
        let threshold = self.threshold();
        if before.is_some() && old_threshold != threshold {
            self.invalidate_idle();
            self.idle_floor = threshold
                .filter(|&value| !frame.resume && old_threshold.is_none_or(|old| value < old))
                .map(|_| now.saturating_add(seconds(self.settings.values().acdc_grace_sec)));
        }
        self.handle_wake(now, &mut frame);

        let (mut tier, mut cause) = self.select(now, threshold, &frame);
        if let Some((at, generation, outcome)) = frame.apply
            && at >= self.now
            && generation == self.compute_generation
            && self.reported_apply != Some(generation)
            && !frame.apply_context_changed
            && before.is_some_and(|state| state.tier == Tier::Drowsy)
            && tier != Tier::Active
            && self.context.access.value == SessionAccess::Authorized
        {
            self.reported_apply = Some(generation);
            self.apply_outcome(now, outcome, &mut frame);
            if !matches!(outcome, ApplyOutcome::Verified) && tier == Tier::Drowsy {
                (tier, cause) = (Tier::Away, Cause::ApplyFailed);
            }
        }
        self.track_tier(now, tier, cause);
        let effective = self.effective_state(tier, now);
        if effective.sampling == Sampling::Stopped
            && before.is_some_and(|prior| prior.sampling != Sampling::Stopped)
            && self.load_generation == previous_load_generation
        {
            self.invalidate_load();
        }
        if self.load_generation != previous_load_generation {
            self.load_since = now;
        }

        let cause = if before.is_none()
            && self.lifecycle == Lifecycle::Running
            && self.gate.value == Gate::Enabled
            && self.manual.is_none()
            && self.leases.is_empty()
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
            self.compute_generation += 1;
        }

        self.effective = Some(effective);
        self.now = now;
        self.set_deadline(now, effective, threshold);
        Decision {
            effective,
            transition,
            next_deadline: self.next_deadline,
            load_generation: self.load_generation,
            compute_generation: self.compute_generation,
        }
    }

    fn ingest(&mut self, at: Millis, now: Millis, signal: Signal<'_>, frame: &mut Frame) {
        match signal {
            Signal::Suspend
            | Signal::ResumeAutomatic
            | Signal::ResumeInteractive
            | Signal::EndSession(true)
            | Signal::Quit => {
                if at >= self.now {
                    self.lifecycle_event(at, signal, frame);
                }
            }
            Signal::Gate(gate) => {
                if self.gate.put(at, gate) {
                    frame.apply_context_changed = true;
                    if gate != Gate::Enabled {
                        self.manual = None;
                        self.manual_at = Some(at);
                    }
                    self.invalidate_load();
                    self.invalidate_idle();
                    frame.control = Some(match gate {
                        Gate::Disabled => Cause::PolicyDisabled,
                        Gate::Paused => Cause::PolicyPaused,
                        Gate::Enabled => Cause::PolicyEnabled,
                    });
                }
            }
            Signal::QueryEndSession | Signal::EndSession(false) => {}
            _ if self.lifecycle == Lifecycle::Suspended => {}
            Signal::Lock(value) => {
                let previous = self.context.locked.value;
                if self.context.locked.put(at, value) {
                    self.wake_floor = self.wake_floor.max(at);
                    self.mouse = None;
                    self.invalidate_idle();
                    if value == Some(false)
                        && self.leases.is_empty()
                        && (!self.automatic_resume || previous.is_some())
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
                    self.wake_floor = self.wake_floor.max(at);
                    self.mouse = None;
                    self.invalidate_idle();
                    if value == Some(true)
                        && self.leases.is_empty()
                        && (!self.automatic_resume || previous.is_some())
                    {
                        frame.wake(at, Cause::ConsoleConnected, InputOrigin::Unknown);
                    } else {
                        frame.cause = Some(Cause::ConsoleDisconnected);
                    }
                }
            }
            Signal::Rdp(value) => {
                if self.context.rdp.put(at, value) {
                    self.wake_floor = self.wake_floor.max(at);
                    self.mouse = None;
                    self.invalidate_idle();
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
                    self.invalidate_idle();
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
                            self.idle_retry = None;
                        }
                        frame.cause = Some(Cause::ContextChanged);
                    }
                }
            }
            Signal::Display(value) => {
                if self.context.display.put(at, value) {
                    if value == Some(DisplayState::Off) {
                        frame.idle_recheck = true;
                        self.idle_retry = None;
                    }
                    frame.cause = Some(Cause::DisplayChanged);
                }
            }
            Signal::AwayInhibited(value) => {
                frame.inhibitor_read |= at >= self.now && self.context.inhibited.accepts(at);
                if self.context.inhibited.put(at, value) && value == Some(false) {
                    frame.idle_recheck = true;
                    self.idle_retry = None;
                }
            }
            Signal::InputTick(value) if at >= self.now => {
                let read = self.idle.checked_at.is_none_or(|prior| at >= prior);
                frame.input_read |= at >= self.now && read;
                if let Some(origin) =
                    self.idle
                        .observe(at, value, self.resume_at, !self.leases.is_empty())
                {
                    frame.wake(at, Cause::LocalInput, origin);
                }
                if read && !self.idle.valid {
                    self.invalidate_idle();
                }
            }
            Signal::InputPulse(InputOrigin::ProbableLocal) => {
                frame.wake(at, Cause::LocalInput, InputOrigin::ProbableLocal);
            }
            Signal::LocalMouseMotion(counts) => self.mouse_motion(at, counts, frame),
            Signal::Power(value) => {
                frame.power_read |= at >= self.now && self.context.power.accepts(at);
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
            Signal::Settings(settings) if at >= self.now && settings != self.settings => {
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
            } => self.observe_load(at, generation, interval, cores),
            Signal::Apply {
                generation,
                outcome,
            } if generation == self.compute_generation => {
                if frame.apply.is_none_or(|(prior, _, _)| at > prior) {
                    frame.apply = Some((at, generation, outcome));
                }
            }
            Signal::ApplyContextChanged if at >= self.now => {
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
        self.idle_admitted = false;
        self.idle_retry = None;
        self.idle_recheck_at = None;
        if self
            .next_deadline
            .is_some_and(|due| due.purpose == DeadlinePurpose::IdleRead)
        {
            self.next_deadline = None;
        }
    }

    fn invalidate_load(&mut self) {
        self.load = LoadHistory::default();
        self.load_generation += 1;
        if self
            .next_deadline
            .is_some_and(|due| due.purpose == DeadlinePurpose::LoadConfirmation)
        {
            self.next_deadline = None;
        }
    }

    fn lifecycle_event(&mut self, at: Millis, signal: Signal<'_>, frame: &mut Frame) {
        if matches!(signal, Signal::ResumeAutomatic) && self.resume_at.is_some()
            || matches!(signal, Signal::ResumeInteractive) && self.interactive_resume_seen
        {
            return;
        }
        // Automatic then interactive resume is one observation epoch. Retain the first resume
        // time for clamping, but discard its input and load baselines on the interactive signal.
        self.boundary = at;
        self.wake_floor = at;
        let shutdown = matches!(signal, Signal::EndSession(true) | Signal::Quit);
        if !shutdown {
            self.context = Context::default();
        }
        self.idle = Idle::default();
        self.idle_floor = None;
        self.invalidate_idle();
        self.invalidate_load();
        self.manual = None;
        self.manual_at = Some(at);
        self.shutdown_display_yield =
            shutdown && (!self.leases.is_empty() || self.handoff_until.is_some());
        self.leases.clear();
        self.leased_active = false;
        self.handoff_until = None;
        self.mouse = None;
        self.flap_count = 0;
        self.drowsy_at = None;
        self.apply.reset();
        self.stabilize = None;
        self.next_deadline = None;
        frame.wake = None;
        frame.local_wake = None;
        frame.input_read = false;
        frame.power_read = false;
        frame.inhibitor_read = false;
        frame.idle_recheck = false;
        frame.apply = None;
        frame.apply_context_changed = true;
        match signal {
            Signal::Suspend => {
                self.lifecycle = Lifecycle::Suspended;
                self.resume_at = None;
                self.automatic_resume = false;
                self.interactive_resume_seen = false;
                frame.control = Some(Cause::Suspend);
            }
            Signal::EndSession(true) | Signal::Quit => {
                self.lifecycle = Lifecycle::Shutdown;
                frame.control = Some(Cause::Shutdown);
            }
            Signal::ResumeAutomatic | Signal::ResumeInteractive => {
                self.lifecycle = Lifecycle::Running;
                self.automatic_resume = matches!(signal, Signal::ResumeAutomatic);
                if self.automatic_resume {
                    self.resume_at = Some(at);
                    self.stabilize =
                        Some(at.saturating_add(self.settings.values().resume_stabilize_ms));
                } else {
                    self.resume_at.get_or_insert(at);
                    self.interactive_resume_seen = true;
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
            at >= self.wake_floor
                && at >= self.now
                && (self.effective.is_some() || cause == Cause::LocalInput)
                && !(frame.resume
                    && matches!(cause, Cause::SessionUnlocked | Cause::ConsoleConnected))
        };
        frame.wake = frame.local_wake.filter(|&wake| usable(wake)).or_else(|| {
            frame
                .wake
                .filter(|&wake| self.leases.is_empty() && usable(wake))
        });
        let Some((_, _, origin)) = frame.wake else {
            return;
        };
        self.idle.reset(now);
        self.idle_floor = None;
        self.invalidate_idle();
        self.automatic_resume = false;
        if origin == InputOrigin::ProbableLocal {
            self.stabilize = None;
            if !self.leases.is_empty() {
                self.leased_active = true;
            }
        }
    }

    fn mouse_motion(&mut self, at: Millis, counts: u32, frame: &mut Frame) {
        if counts == 0
            || at < self.wake_floor
            || at < self.now
            || !self.context.unlocked_local()
            || self.mouse.is_some_and(|(_, latest, _)| at < latest)
        {
            return;
        }
        let p = self.settings.values();
        let (start, _, total) = self
            .mouse
            .filter(|&(start, _, _)| at - start <= p.mouse_wake_window_ms)
            .unwrap_or((at, at, 0));
        let total = total.saturating_add(counts);
        self.mouse = Some((start, at, total));
        if total >= p.mouse_wake_min_counts {
            self.mouse = None;
            frame.wake(at, Cause::LocalInput, InputOrigin::ProbableLocal);
        }
    }

    fn expire(&mut self, now: Millis, frame: &mut Frame) {
        if self.manual.is_some_and(|manual| now >= manual.expires) {
            self.manual = None;
            self.invalidate_load();
            self.invalidate_idle();
            frame.control = Some(Cause::OverrideExpired);
        }
        let previous_count = self.leases.len();
        self.leases
            .retain(|_, lease| lease.expires.is_none_or(|expiry| now < expiry));
        if self.leases.len() != previous_count {
            frame.control = Some(Cause::LeaseExpired);
            if self.leases.is_empty() {
                self.end_lease(now);
            }
        }
        if self.handoff_until.is_some_and(|until| now >= until) {
            self.handoff_until = None;
            frame.cause = Some(Cause::LeaseHandoff);
        }
    }

    fn end_lease(&mut self, at: Millis) {
        self.leased_active = false;
        self.handoff_until =
            Some(at.saturating_add(self.settings.values().lease_handoff_stabilize_ms));
        self.invalidate_load();
        self.invalidate_idle();
    }

    fn lease_command(&mut self, at: Millis, now: Millis, action: LeaseAction, frame: &mut Frame) {
        if at < self.now || self.lease_action_at.is_some_and(|prior| at < prior) {
            return;
        }
        self.lease_action_at = Some(at);
        let leased = !self.leases.is_empty();
        let expires = |ttl: Option<u32>| {
            at.saturating_add(seconds(
                ttl.unwrap_or(self.settings.values().remote_stream_lease_ttl_sec)
                    .clamp(60, 14_400),
            ))
        };
        let cause = match action {
            LeaseAction::Acquire(key, kind) => {
                if self.last_lease_id.is_some_and(|last| key.id <= last) {
                    return;
                }
                self.last_lease_id = Some(key.id);
                let expires = match kind {
                    LeaseKind::Bound => None,
                    LeaseKind::Unbound { ttl_sec } => Some(expires(ttl_sec)),
                };
                self.leases.insert(
                    key.id,
                    Lease {
                        owner: key.owner,
                        expires,
                    },
                );
                self.handoff_until = None;
                self.invalidate_load();
                self.invalidate_idle();
                Cause::LeaseAcquired
            }
            LeaseAction::Renew(key, ttl) => {
                let until = expires(ttl);
                if let Some(lease) = self
                    .leases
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
                let authorized = self.leases.get(&key.id).is_some_and(|lease| {
                    lease.owner == key.owner && (!process_exited || lease.expires.is_none())
                });
                if !authorized {
                    return;
                }
                self.leases.remove(&key.id);
                if process_exited {
                    Cause::LeaseProcessExited
                } else {
                    Cause::LeaseReleased
                }
            }
            LeaseAction::ReleaseAll if leased => {
                self.leases.clear();
                Cause::LeaseReleased
            }
            LeaseAction::LocalTakeover
                if leased
                    && self.gate.value == Gate::Enabled
                    && self.context.access.value == SessionAccess::Authorized =>
            {
                self.leased_active = true;
                self.idle.reset(at);
                Cause::LeaseOverridden
            }
            _ => return,
        };
        if leased && self.leases.is_empty() {
            self.end_lease(now);
        }
        frame.control = Some(cause);
    }

    fn override_command(&mut self, at: Millis, signal: Signal<'_>, frame: &mut Frame) {
        if at < self.now
            || self.manual_at.is_some_and(|prior| at < prior)
            || self.gate.value != Gate::Enabled
        {
            return;
        }
        self.manual_at = Some(at);
        match signal {
            Signal::Force(target) => {
                // A fresh Drowsy request can retry a tripped breaker after cooldown.
                let blocked =
                    self.apply.structural || self.apply.cooldown.is_some_and(|until| at < until);
                self.manual = Some(Override {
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
            Signal::ReleaseOverride if self.manual.take().is_some() => {
                frame.control = Some(Cause::OverrideReleased);
            }
            _ => return,
        }
        self.invalidate_idle();
        self.invalidate_load();
    }

    fn observe_load(
        &mut self,
        at: Millis,
        generation: u64,
        interval: Millis,
        cores: Option<&[f64]>,
    ) {
        if generation != self.load_generation
            || at < self.load_since
            || self
                .effective
                .is_none_or(|state| state.sampling == Sampling::Stopped)
        {
            return;
        }
        let expires = at.saturating_add(2 * interval.min(15_000) + 2_000);
        let p = self.settings.values();
        let load = cores
            .filter(|_| (1_000..=15_000).contains(&interval))
            .and_then(|cores| Load::from_cores(cores, p.busy_core_floor_pct));
        self.load
            .observe(at, expires, load, self.drowsy_at.is_some(), p);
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
        if let Some(manual) = &mut self.manual {
            manual.failed = true;
        }
        self.invalidate_load();
        frame.cause = Some(Cause::ApplyFailed);
    }

    fn select(&mut self, now: Millis, threshold: Option<Millis>, frame: &Frame) -> (Tier, Cause) {
        let context_cause = frame.cause.unwrap_or(Cause::ContextChanged);
        if self.lifecycle != Lifecycle::Running {
            let cause = match self.lifecycle {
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
        if self.stabilize.is_some_and(|until| now < until) {
            return (Tier::Active, Cause::Resume);
        }
        self.stabilize = None;

        let (tier, cause) = if let Some(manual) = self.manual {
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
        } else if !self.leases.is_empty() {
            if self.leased_active {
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
        let prior = self.effective.map(|effective| effective.tier);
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
        } else if self.automatic_resume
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

        if let Some(entered) = self.drowsy_at {
            if !self.load.expires.is_some_and(|expiry| now < expiry) {
                return match (self.load.at, self.load.expires) {
                    (Some(_), None) => (Tier::Away, Cause::LoadUnavailable),
                    _ => (Tier::Away, Cause::StaleEvidence),
                };
            }
            if self.load.busy_samples >= self.settings.values().load_exit_confirm_samples {
                let stay = now.saturating_sub(entered);
                if stay >= seconds(self.settings.values().drowsy_stable_stay_sec) {
                    self.flap_count = 0;
                } else if stay < seconds(self.settings.values().drowsy_short_stay_sec) {
                    self.flap_count = self.flap_count.saturating_add(1);
                }
                return (Tier::Away, Cause::SustainedLoad);
            }
            return (Tier::Drowsy, Cause::ContextChanged);
        }

        let dwell_complete = self
            .load
            .quiet_since
            .zip(self.load.at)
            .is_some_and(|(start, latest)| latest.saturating_sub(start) >= self.dwell());
        if prior == Some(Tier::Away)
            && dwell_complete
            && self.load.expires.is_some_and(|expiry| now < expiry)
        {
            return (Tier::Drowsy, Cause::LowLoad);
        }

        let cause = match frame.cause {
            _ if away_cause == Cause::Resume => Cause::Resume,
            Some(Cause::RemoteDisconnected | Cause::PowerChanged | Cause::LeaseHandoff) => {
                frame.cause.unwrap()
            }
            _ if self.load.at.is_some() && self.load.expires.is_none() => Cause::LoadUnavailable,
            _ => away_cause,
        };
        (Tier::Away, cause)
    }

    fn idle_away(&mut self, now: Millis, threshold: Option<Millis>, frame: &Frame) -> bool {
        let Some(threshold) = threshold else {
            return false;
        };
        if !self.context.unlocked_local()
            || self.idle.age(now) < threshold
            || self.idle_floor.is_some_and(|floor| now < floor)
        {
            return false;
        }
        if self.idle_admitted && self.context.inhibited.value == Some(false) && self.idle.valid {
            return true;
        }
        self.idle_admitted = false;
        if self.idle_retry.is_some_and(|retry| now < retry) {
            return false;
        }
        let refreshed = frame.input_read
            && frame.inhibitor_read
            && (frame.power_read || self.settings.values().away_idle_override_sec.is_some());
        if refreshed {
            self.idle_recheck_at = None;
        } else if frame.idle_recheck {
            self.idle_recheck_at = Some(now);
        }
        if refreshed && self.idle.valid && self.context.inhibited.value == Some(false) {
            if self.effective.is_none() && self.context.display.value != Some(DisplayState::Off) {
                self.idle_floor =
                    Some(now.saturating_add(seconds(self.settings.values().acdc_grace_sec)));
                return false;
            }
            self.idle_admitted = true;
            return true;
        }
        self.idle_retry = Some(now.saturating_add(threshold.max(60_000)));
        false
    }

    fn dwell(&self) -> Millis {
        let p = self.settings.values();
        let base = seconds(p.drowsy_dwell_sec);
        let cap = seconds(p.drowsy_backoff_max_sec).max(base);
        base.saturating_mul(1 << self.flap_count.min(32)).min(cap)
    }

    fn track_tier(&mut self, now: Millis, tier: Tier, cause: Cause) {
        let prior = self.effective.map(|state| state.tier);
        if tier == Tier::Active && prior != Some(Tier::Active) {
            self.flap_count = 0;
            self.apply.reset();
        }
        if tier == Tier::Drowsy && self.manual.is_none() {
            let entered = *self.drowsy_at.get_or_insert(now);
            if now.saturating_sub(entered) >= seconds(self.settings.values().drowsy_stable_stay_sec)
            {
                self.flap_count = 0;
            }
        } else {
            self.drowsy_at = None;
        }
        if prior != Some(tier) && tier != Tier::Drowsy {
            let busy_exit = cause == Cause::SustainedLoad;
            self.invalidate_load();
            self.load.busy = busy_exit;
            if tier == Tier::Active && cause != Cause::IdleNever {
                self.idle_admitted = false;
            }
        }
    }

    fn effective_state(&self, tier: Tier, now: Millis) -> Effective {
        let allowed = self.lifecycle == Lifecycle::Running
            && self.gate.value == Gate::Enabled
            && self.stabilize.is_none();
        let leased = !self.leases.is_empty();
        let authorized = self.context.access.value == SessionAccess::Authorized;
        let sampling = if allowed
            && authorized
            && !leased
            && self.manual.is_none()
            && self.context.rdp.value == Some(false)
            && self.context.local.value.is_some()
            && self.context.power.value.is_some()
            && (!self.context.unlocked_local() || self.context.presence.value.is_some())
            && tier != Tier::Active
            && !self.apply.blocked(now)
        {
            let p = self.settings.values();
            if let Some(at) = self.load.confirm_at.filter(|_| tier == Tier::Drowsy) {
                Sampling::Confirm { at }
            } else {
                let interval = match tier {
                    Tier::Drowsy => p.drowsy_sample_interval_sec,
                    _ if self.load.busy && self.load.expires.is_none_or(|expiry| now < expiry) => {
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
            || self.handoff_until.is_some()
            || self.shutdown_display_yield
        {
            DisplayPolicy::Yielded
        } else if !allowed || self.manual.is_some() {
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
            lifecycle: self.lifecycle,
            gate: self.gate.value,
            session_access: self.context.access.value,
            manual_override: self.manual.map(|manual| manual.target),
            live_leases: self.leases.len(),
            display,
            raw_input: allowed && tier != Tier::Active && self.context.unlocked_local(),
            sampling,
            throttles_stream: leased && tier == Tier::Drowsy && self.manual.is_some(),
        }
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
            self.leases.values().filter_map(|lease| lease.expires).min(),
            Reconcile,
        );
        if self.lifecycle == Lifecycle::Running && self.gate.value == Gate::Enabled {
            consider(self.manual.map(|manual| manual.expires), Reconcile);
            if self.context.access.value != SessionAccess::OtherLocalConsole {
                consider(self.stabilize, Reconcile);
                consider(self.handoff_until, Reconcile);
                if self.manual.is_none() && self.leases.is_empty() {
                    if effective.tier == Tier::Active && self.context.unlocked_local() {
                        consider(
                            threshold.map(|threshold| {
                                let due = now
                                    .saturating_add(threshold.saturating_sub(self.idle.age(now)));
                                due.max(self.idle_floor.unwrap_or(0))
                                    .max(self.idle_retry.unwrap_or(0))
                            }),
                            IdleRead,
                        );
                    }
                    if effective.tier == Tier::Away && !self.apply.tripped && !self.apply.structural
                    {
                        consider(self.apply.cooldown, Reconcile);
                    }
                    if effective.sampling != Sampling::Stopped {
                        consider(self.load.expires, Reconcile);
                        if let Sampling::Confirm { at } = effective.sampling {
                            consider(Some(at), LoadConfirmation);
                        }
                    }
                }
            }
        }
        if effective.tier == Tier::Active
            && self.lifecycle == Lifecycle::Running
            && self.gate.value == Gate::Enabled
            && self.manual.is_none()
            && self.leases.is_empty()
            && self.context.access.value != SessionAccess::OtherLocalConsole
            && self.context.unlocked_local()
            && threshold.is_some()
            && let Some(at) = self.idle_recheck_at
        {
            next = Some((at, IdleRead));
        }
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
