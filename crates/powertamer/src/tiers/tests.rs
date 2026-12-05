use super::{settings::Parameters, *};
use crate::clock::{Clock, test_support::FakeClock};
use crate::events::{DisplayState, PowerSource, UserPresence};

const UPTIME: Millis = 300_000;
const QUIET: [f64; 32] = [2.8125; 32];
const IDLE_TICK: u32 = 220_000;

fn power(ac: u32, dc: u32) -> PowerContext {
    PowerContext {
        plan: 1,
        overlay: None,
        source: PowerSource::Ac,
        ac_video_timeout_sec: Some(ac),
        dc_video_timeout_sec: Some(dc),
        energy_saver: Some(false),
    }
}

fn tick(last_input_tick: u32, uptime: Millis, origin: InputOrigin) -> Signal<'static> {
    Signal::InputTick(Some(InputTick {
        last_input_tick,
        uptime,
        origin,
    }))
}

fn key(id: u64) -> LeaseKey {
    LeaseKey { id, owner: 1 }
}

fn lease(action: LeaseAction) -> Signal<'static> {
    Signal::Lease(action)
}

fn context(locked: bool, display: Option<DisplayState>) -> [Signal<'static>; 6] {
    [
        Signal::Lock(Some(locked)),
        Signal::LocalConsole(Some(true)),
        Signal::Rdp(Some(false)),
        Signal::SessionAccess(SessionAccess::Authorized),
        Signal::Presence(Some(UserPresence::Inactive)),
        Signal::Display(display),
    ]
}

struct Run {
    clock: FakeClock,
    machine: Machine,
    last: Option<Decision>,
}

impl Run {
    fn new(settings: Parameters) -> Self {
        Self {
            clock: FakeClock::new(0),
            machine: Machine::new(Settings::try_from(settings).unwrap()),
            last: None,
        }
    }

    fn default_run() -> Self {
        Self::new(Parameters::default())
    }

    fn now(&self) -> Millis {
        self.clock.now_monotonic_ms()
    }

    fn decision(&self) -> Decision {
        self.last.unwrap()
    }

    fn deadline(&self) -> Deadline {
        self.decision().next_deadline.unwrap()
    }

    fn stamp<'a>(&self, signals: impl IntoIterator<Item = Signal<'a>>) -> Vec<Observation<'a>> {
        signals
            .into_iter()
            .map(|signal| Observation {
                at: self.now(),
                signal,
            })
            .collect()
    }

    fn send<'a>(&mut self, signals: impl IntoIterator<Item = Signal<'a>>) -> Decision {
        let observations = self.stamp(signals);
        self.send_stamped(&observations)
    }

    fn send_stamped(&mut self, observations: &[Observation<'_>]) -> Decision {
        let decision = self.machine.observe(&self.clock, observations);
        self.last = Some(decision);
        decision
    }

    fn advance(&self, elapsed: Millis) {
        self.clock.advance_ms(elapsed);
    }

    fn wake<'a>(&mut self, signals: impl IntoIterator<Item = Signal<'a>>) -> Decision {
        let deadline = self.deadline();
        self.advance(deadline.at.saturating_sub(self.now()));
        let observations = self.stamp(signals);
        let decision = self
            .machine
            .wake(&self.clock, deadline, &observations)
            .unwrap();
        self.last = Some(decision);
        decision
    }

    fn idle_reads(&self, power: PowerContext, inhibited: Option<bool>) -> [Signal<'static>; 3] {
        [
            Signal::Power(Some(power)),
            Signal::AwayInhibited(inhibited),
            tick(IDLE_TICK, UPTIME + self.now(), InputOrigin::Unknown),
        ]
    }

    fn startup(
        &mut self,
        locked: bool,
        display: Option<DisplayState>,
        power: PowerContext,
        inhibited: Option<bool>,
    ) -> Decision {
        self.send(
            context(locked, display)
                .into_iter()
                .chain(self.idle_reads(power, inhibited)),
        )
    }

    fn load(&mut self, elapsed: Millis, interval: Millis, cores: Option<&[f64]>) -> Decision {
        let generation = self.decision().load_generation;
        self.advance(elapsed);
        self.send([Signal::Load {
            generation,
            interval,
            cores,
        }])
    }

    fn quiet_for(&mut self, seconds: Millis) -> Decision {
        let mut decision = self.load(0, 5_000, Some(&QUIET));
        for _ in 0..seconds / 5 {
            decision = self.load(5_000, 5_000, Some(&QUIET));
        }
        decision
    }

    fn apply(&mut self, outcome: ApplyOutcome) -> Decision {
        self.send([Signal::Apply {
            generation: self.decision().compute_generation,
            outcome,
        }])
    }
}

fn transition(decision: Decision, tier: Tier, cause: Cause) -> Transition {
    assert_eq!(decision.effective.tier, tier);
    let transition = decision.transition.unwrap();
    assert_eq!(transition.cause, cause);
    assert!(!transition.cause.as_str().is_empty());
    transition
}

#[test]
fn startup_away_when_locked_or_idle_with_displays_off() {
    for (locked, display) in [(true, DisplayState::On), (false, DisplayState::Off)] {
        let mut run = Run::default_run();
        let decision = run.startup(locked, Some(display), power(60, 60), Some(false));
        transition(decision, Tier::Away, Cause::StartupAway);
        assert_eq!(decision.effective.raw_input, !locked);
        assert_eq!(
            decision.effective.sampling,
            Sampling::Steady { interval: 5_000 }
        );
    }
}

#[test]
fn startup_idle_with_displays_on_dimmed_or_unknown_gets_grace() {
    for display in [Some(DisplayState::On), Some(DisplayState::Dimmed), None] {
        let mut run = Run::default_run();
        transition(
            run.startup(false, display, power(60, 60), Some(false)),
            Tier::Active,
            Cause::StartupActive,
        );
        assert_eq!(run.deadline().at, 15_000);
        assert_eq!(run.deadline().purpose, DeadlinePurpose::IdleRead);
        run.advance(15_000);
        transition(
            run.wake(run.idle_reads(power(60, 60), Some(false))),
            Tier::Away,
            Cause::IdleTimeout,
        );
    }
}

#[test]
fn startup_other_session_and_unknown_session_keep_normal_performance() {
    let mut run = Run::default_run();
    let decision = run.send([
        Signal::Lock(Some(true)),
        Signal::SessionAccess(SessionAccess::OtherLocalConsole),
    ]);
    transition(decision, Tier::Active, Cause::StartupOtherSession);
    assert_eq!(decision.effective.display, DisplayPolicy::Yielded);
    assert!(decision.next_deadline.is_none());

    let mut run = Run::default_run();
    let decision = run.send([]);
    transition(decision, Tier::Active, Cause::StartupActive);
    assert_eq!(decision.effective.sampling, Sampling::Stopped);
    assert_eq!(decision.effective.session_access, SessionAccess::Unknown);
}

#[test]
fn never_timeout_and_unreadable_timeout_do_not_poll_while_active() {
    for ac in [Some(0), None] {
        let mut run = Run::default_run();
        let decision = run.startup(
            false,
            Some(DisplayState::Off),
            PowerContext {
                ac_video_timeout_sec: ac,
                ..power(0, 60)
            },
            Some(false),
        );
        assert_eq!(decision.effective.tier, Tier::Active);
        assert!(decision.next_deadline.is_none());
        run.advance(3_600_000);
        let decision = run.send([Signal::Display(Some(DisplayState::On))]);
        assert_eq!(decision.effective.tier, Tier::Active);
        assert!(decision.next_deadline.is_none());
    }
    let mut run = Run::new(Parameters {
        away_idle_override_sec: Some(60),
        ..Parameters::default()
    });
    transition(
        run.startup(false, Some(DisplayState::Off), power(0, 0), Some(false)),
        Tier::Away,
        Cause::StartupAway,
    );
}

#[test]
fn power_plan_and_acdc_changes_shorten_with_grace_and_cancel_old_deadlines() {
    let mut run = Run::default_run();
    let ac = power(120, 60);
    run.startup(false, Some(DisplayState::Off), ac, Some(false));
    let old = run.deadline();
    assert_eq!(old.at, 40_000);
    let dc = PowerContext {
        source: PowerSource::ShortTerm,
        ..ac
    };
    run.advance(1_000);
    run.send([Signal::Power(Some(dc))]);
    assert_eq!(run.deadline().at, 16_000);

    let long_plan = PowerContext {
        plan: 2,
        ..power(180, 180)
    };
    run.advance(1_000);
    run.send([Signal::Power(Some(long_plan))]);
    assert_eq!(run.deadline().at, 100_000);
    run.advance(38_000);
    let reads = run.stamp(run.idle_reads(dc, Some(false)));
    assert!(run.machine.wake(&run.clock, old, &reads).is_none());

    let never_plan = PowerContext {
        plan: 3,
        ..power(0, 0)
    };
    assert!(
        run.send([Signal::Power(Some(never_plan))])
            .next_deadline
            .is_none()
    );
    let ac = PowerContext {
        plan: 4,
        energy_saver: Some(true),
        ..ac
    };
    run.send([Signal::Power(Some(ac))]);
    assert_eq!(run.deadline().at, 55_000);
    run.advance(15_000);
    transition(
        run.wake(run.idle_reads(ac, Some(false))),
        Tier::Away,
        Cause::IdleTimeout,
    );
}

#[test]
fn inhibitor_recheck_on_display_off_or_inactive_presence_bypasses_retry() {
    for trigger in [
        Signal::Display(Some(DisplayState::Off)),
        Signal::Presence(Some(UserPresence::Inactive)),
    ] {
        let mut run = Run::default_run();
        let plan = power(75, 75);
        let signals = context(false, Some(DisplayState::On))
            .into_iter()
            .filter(|signal| !matches!(signal, Signal::Presence(_)))
            .chain([Signal::Presence(Some(UserPresence::Absent))])
            .chain(run.idle_reads(plan, None));
        run.send(signals);
        assert_eq!(run.deadline().at, 75_000);
        run.advance(10);
        assert_eq!(run.send([trigger]).effective.tier, Tier::Active);
        assert_eq!(run.deadline().at, 10);
        transition(
            run.wake(run.idle_reads(plan, Some(false))),
            Tier::Away,
            Cause::IdleTimeout,
        );
    }
}

#[test]
fn short_windows_timeout_inhibitor_retries_at_most_once_per_minute() {
    let mut run = Run::default_run();
    let plan = power(10, 10);
    run.startup(false, Some(DisplayState::Off), plan, Some(true));
    assert_eq!(run.deadline().at, 60_000);
    run.advance(60_000);
    assert_eq!(
        run.wake(run.idle_reads(plan, None)).effective.tier,
        Tier::Active
    );
    assert_eq!(run.deadline().at, 120_000);
}

#[test]
fn idle_deadline_accepts_requested_reads_delivered_after_another_source() {
    let mut run = Run::default_run();
    let plan = power(90, 90);
    run.startup(false, Some(DisplayState::On), plan, Some(false));
    let request = run.deadline();
    run.advance(request.at);
    let reads = run.stamp(run.idle_reads(plan, Some(false)));

    run.advance(1);
    assert_eq!(
        run.send([Signal::Display(Some(DisplayState::Dimmed))])
            .effective
            .tier,
        Tier::Active
    );
    assert_eq!(run.deadline(), request);
    transition(
        run.machine.wake(&run.clock, request, &reads).unwrap(),
        Tier::Away,
        Cause::IdleTimeout,
    );
}

#[test]
fn delayed_input_ticks_use_source_order_and_can_wake_an_unlocked_console() {
    let mut run = Run::default_run();
    run.startup(false, Some(DisplayState::Off), power(60, 60), Some(false));
    run.advance(10);
    let latest = run.stamp([tick(IDLE_TICK, UPTIME + run.now(), InputOrigin::Unknown)]);
    run.advance(1);
    run.send([Signal::Display(Some(DisplayState::Dimmed))]);
    assert_eq!(run.send_stamped(&latest).effective.tier, Tier::Away);

    let older = Observation {
        at: latest[0].at - 1,
        signal: Signal::InputTick(None),
    };
    assert_eq!(run.send_stamped(&[older]).effective.tier, Tier::Away);

    run.advance(10);
    let wake = run.stamp([tick(
        IDLE_TICK + 1,
        UPTIME + run.now(),
        InputOrigin::Unknown,
    )]);
    run.advance(1);
    run.send([Signal::Display(Some(DisplayState::On))]);
    let event = transition(run.send_stamped(&wake), Tier::Active, Cause::LocalInput);
    assert_eq!(event.origin, Some(InputOrigin::Unknown));
}

#[test]
fn requested_input_reads_are_discarded_across_session_and_lifecycle_fences() {
    for fence in [
        Signal::Lock(Some(true)),
        Signal::SessionAccess(SessionAccess::ReadOnly),
        Signal::ResumeInteractive,
    ] {
        let mut run = Run::default_run();
        let plan = power(90, 90);
        run.startup(false, Some(DisplayState::Off), plan, Some(false));
        let request = run.deadline();
        run.advance(request.at);
        let reads = run.stamp(run.idle_reads(plan, Some(false)));

        run.advance(1);
        run.send([fence]);
        assert!(run.machine.wake(&run.clock, request, &reads).is_none());

        // Without the request token, the capture time still fences an old observation.
        let valid = run.machine.idle.valid;
        let age = run.machine.idle.age(run.now());
        run.send_stamped(&[
            Observation {
                at: request.at,
                signal: tick(IDLE_TICK + 1, UPTIME + request.at, InputOrigin::Unknown),
            },
            Observation {
                at: request.at,
                signal: Signal::InputTick(None),
            },
        ]);
        assert_eq!(run.machine.idle.valid, valid);
        assert_eq!(run.machine.idle.age(run.now()), age);
    }
}

#[test]
fn authorization_change_in_the_callback_invalidates_earlier_reads_in_that_turn() {
    let mut run = Run::default_run();
    let plan = power(90, 90);
    run.startup(false, Some(DisplayState::Off), plan, Some(false));
    let reads = run
        .idle_reads(plan, Some(false))
        .into_iter()
        .chain([Signal::SessionAccess(SessionAccess::ReadOnly)]);
    let decision = run.wake(reads);
    assert_eq!(decision.effective.tier, Tier::Active);
    assert_eq!(decision.effective.session_access, SessionAccess::ReadOnly);
}

#[test]
fn delayed_input_tick_cannot_move_idle_before_a_newer_physical_wake() {
    let mut run = Run::default_run();
    run.startup(false, Some(DisplayState::Off), power(60, 60), Some(false));
    run.advance(10);
    let read = run.stamp([Signal::InputTick(None)]);
    run.advance(1);
    run.send([Signal::InputPulse(InputOrigin::ProbableLocal)]);
    let deadline = run.deadline();
    assert_eq!(deadline.at, run.now() + 60_000);
    run.advance(1);
    assert_eq!(run.send_stamped(&read).next_deadline, Some(deadline));
}

#[test]
fn idle_deadline_requires_input_measured_at_or_after_the_request() {
    let mut run = Run::default_run();
    let plan = power(90, 90);
    run.startup(false, Some(DisplayState::Off), plan, Some(false));
    let request = run.deadline();
    run.advance(request.at);
    let mut reads = run.stamp(run.idle_reads(plan, Some(false)));
    reads[2].at -= 1;
    let decision = run.machine.wake(&run.clock, request, &reads).unwrap();
    assert_eq!(decision.effective.tier, Tier::Active);
    assert_eq!(decision.next_deadline.unwrap().at, request.at + 90_000);
}

#[test]
fn input_tick_anchor_carries_idle_across_multiple_32_bit_wraps() {
    let mut run = Run::default_run();
    let wrap = 1_u64 << 32;
    let initial = tick(u32::MAX - 50, wrap - 1, InputOrigin::Unknown);
    run.send(
        context(false, Some(DisplayState::Off))
            .into_iter()
            .chain([Signal::Power(Some(power(0, 0))), initial]),
    );
    // Each gap is shorter than a full period, including the exact u32::MAX boundary.
    for gap in [wrap - 1, wrap - 1, 102] {
        run.advance(gap);
        run.send([tick(
            u32::MAX - 50,
            wrap - 1 + run.now(),
            InputOrigin::Unknown,
        )]);
    }
    let plan = power(60, 60);
    run.send([Signal::Power(Some(plan))]);
    assert_eq!(run.deadline().at, run.now() + 15_000);
    run.advance(15_000);
    let reads = [
        Signal::Power(Some(plan)),
        Signal::AwayInhibited(Some(false)),
        tick(u32::MAX - 50, wrap - 1 + run.now(), InputOrigin::Unknown),
    ];
    transition(run.wake(reads), Tier::Away, Cause::IdleTimeout);
}

#[test]
fn input_tick_gap_of_a_full_period_restarts_idle_without_attributing_input() {
    let wrap = 1_u64 << 32;
    for (gap, last_tick) in [
        (wrap, IDLE_TICK),
        (2 * wrap, IDLE_TICK),
        (wrap + 1, IDLE_TICK + 1),
    ] {
        let mut run = Run::default_run();
        let plan = power(60, 60);
        run.startup(false, Some(DisplayState::Off), plan, Some(false));
        run.advance(gap);
        let event = transition(
            run.send([tick(
                last_tick,
                UPTIME + run.now(),
                InputOrigin::ProbableLocal,
            )]),
            Tier::Active,
            Cause::StaleEvidence,
        );
        assert_eq!(event.origin, None);
        assert_eq!(run.deadline().at, run.now() + 60_000);

        run.advance(60_000);
        let reads = [
            Signal::Power(Some(plan)),
            Signal::AwayInhibited(Some(false)),
            tick(last_tick, UPTIME + run.now(), InputOrigin::Unknown),
        ];
        transition(run.wake(reads), Tier::Away, Cause::IdleTimeout);
    }
}

#[test]
fn ambiguous_input_tick_keeps_a_bound_lease_and_display_yield() {
    for origin in [
        InputOrigin::Unknown,
        InputOrigin::RemoteOrInjected,
        InputOrigin::ProbableLocal,
    ] {
        let mut run = Run::default_run();
        run.startup(false, Some(DisplayState::Off), power(60, 60), Some(false));
        run.send([lease(LeaseAction::Acquire(key(1), LeaseKind::Bound))]);
        run.advance((1_u64 << 32) + 1);
        let decision = run.send([tick(IDLE_TICK + 1, UPTIME + run.now(), origin)]);
        assert_eq!(decision.effective.tier, Tier::Away);
        assert_eq!(decision.effective.display, DisplayPolicy::Yielded);
        assert_eq!(decision.effective.live_leases, 1);
        assert!(decision.transition.is_none());
    }
}

#[test]
fn first_input_tick_after_wrap_or_failed_read_starts_idle_conservatively() {
    let mut run = Run::default_run();
    let initial = tick(1, (1_u64 << 32) + UPTIME, InputOrigin::Unknown);
    let plan = power(60, 60);
    run.send(context(false, Some(DisplayState::Off)).into_iter().chain([
        Signal::Power(Some(plan)),
        Signal::AwayInhibited(Some(false)),
        initial,
    ]));
    assert_eq!(run.deadline().at, 60_000);
    run.advance(60_000);
    run.wake([
        Signal::Power(Some(plan)),
        Signal::AwayInhibited(Some(false)),
        Signal::InputTick(None),
    ]);
    assert_eq!(run.deadline().at, 120_000);
}

#[test]
fn lock_beats_trailing_raw_input_and_wts_flags_have_independent_ordering() {
    let mut run = Run::default_run();
    run.startup(false, Some(DisplayState::Off), power(0, 0), Some(false));
    run.advance(10);
    transition(
        run.send([
            Signal::Lock(Some(true)),
            Signal::InputPulse(InputOrigin::ProbableLocal),
        ]),
        Tier::Away,
        Cause::SessionLocked,
    );
    run.advance(10);
    run.send([Signal::LocalConsole(Some(false))]);
    run.send_stamped(&[Observation {
        at: 9,
        signal: Signal::Lock(Some(false)),
    }]);
    assert_eq!(run.decision().effective.tier, Tier::Away);
    run.send_stamped(&[Observation {
        at: 15,
        signal: Signal::Lock(Some(false)),
    }]);
    assert_eq!(run.decision().effective.tier, Tier::Away);
    run.advance(1);
    transition(
        run.send([Signal::LocalConsole(Some(true))]),
        Tier::Active,
        Cause::ConsoleConnected,
    );
    run.advance(1);
    run.send([Signal::Lock(Some(true))]);
    run.advance(1);
    transition(
        run.send([Signal::Lock(Some(false))]),
        Tier::Active,
        Cause::SessionUnlocked,
    );
}

#[test]
fn physical_input_beats_due_idle_and_carries_normalized_origin() {
    let mut run = Run::default_run();
    let plan = power(90, 90);
    run.startup(false, Some(DisplayState::Off), plan, Some(false));
    run.advance(10_000);
    let signals = run.idle_reads(plan, Some(false)).into_iter().chain([
        Signal::InputPulse(InputOrigin::ProbableLocal),
        tick(
            IDLE_TICK + 1,
            UPTIME + run.now(),
            InputOrigin::RemoteOrInjected,
        ),
    ]);
    assert_eq!(run.wake(signals).effective.tier, Tier::Active);
    assert_eq!(run.deadline().at, 100_000);

    run.advance(90_000);
    run.wake([
        Signal::Power(Some(plan)),
        Signal::AwayInhibited(Some(false)),
        tick(IDLE_TICK + 1, UPTIME + run.now(), InputOrigin::Unknown),
    ]);
    run.advance(1);
    let event = transition(
        run.send([tick(
            IDLE_TICK + 2,
            UPTIME + run.now(),
            InputOrigin::Unknown,
        )]),
        Tier::Active,
        Cause::LocalInput,
    );
    assert_eq!(
        event.origin.map(InputOrigin::as_str),
        Some("unknown_origin")
    );
}

#[test]
fn mouse_requires_nonzero_displacement_in_the_bounded_window() {
    let mut run = Run::default_run();
    run.startup(false, Some(DisplayState::Off), power(60, 60), Some(false));
    assert_eq!(
        run.send([Signal::LocalMouseMotion(4)]).effective.tier,
        Tier::Away
    );
    run.advance(301);
    assert_eq!(
        run.send([Signal::LocalMouseMotion(0), Signal::LocalMouseMotion(2)])
            .effective
            .tier,
        Tier::Away
    );
    run.advance(299);
    let event = transition(
        run.send([Signal::LocalMouseMotion(4)]),
        Tier::Active,
        Cause::LocalInput,
    );
    assert_eq!(event.origin, Some(InputOrigin::ProbableLocal));
}

#[test]
fn interactive_rdp_alone_does_not_establish_absence_and_yields_display() {
    let mut run = Run::default_run();
    run.startup(false, Some(DisplayState::On), power(0, 0), Some(false));
    run.send([Signal::Presence(Some(UserPresence::Present))]);
    run.advance(1);
    let decision = run.send([Signal::Rdp(Some(true))]);
    transition(decision, Tier::Active, Cause::RemoteConnected);
    assert_eq!(decision.effective.display, DisplayPolicy::Yielded);
    run.advance(1);
    let decision = run.send([Signal::Presence(Some(UserPresence::Inactive))]);
    transition(decision, Tier::Away, Cause::RemoteConnected);
    assert_eq!(decision.effective.sampling, Sampling::Stopped);
    assert_eq!(
        run.send([Signal::InputPulse(InputOrigin::RemoteOrInjected)])
            .effective
            .tier,
        Tier::Away
    );
    run.advance(1);
    assert_eq!(
        run.send([Signal::Rdp(Some(false))]).effective.tier,
        Tier::Active
    );
}

#[test]
fn remote_connect_restores_full_compute_immediately_and_discards_old_samples() {
    let mut run = Run::default_run();
    run.startup(true, Some(DisplayState::Off), power(60, 60), Some(false));
    let drowsy = run.quiet_for(120);
    transition(drowsy, Tier::Drowsy, Cause::LowLoad);
    run.advance(1);
    let away = run.send([Signal::Rdp(Some(true))]);
    transition(away, Tier::Away, Cause::RemoteConnected);
    assert_eq!(away.effective.display, DisplayPolicy::Yielded);
    run.advance(1);
    run.send([Signal::Rdp(Some(false))]);
    let decision = run.send([Signal::Load {
        generation: drowsy.load_generation,
        interval: 2_000,
        cores: Some(&QUIET),
    }]);
    assert_eq!(decision.effective.tier, Tier::Away);
    assert_ne!(decision.load_generation, drowsy.load_generation);
}

#[test]
fn suspend_and_automatic_resume_reconcile_then_start_fresh_unattended() {
    let mut run = Run::default_run();
    run.startup(true, Some(DisplayState::Off), power(60, 60), Some(false));
    let drowsy = run.quiet_for(120);
    transition(run.send([Signal::Suspend]), Tier::Active, Cause::Suspend);
    assert!(run.decision().next_deadline.is_none());
    assert_eq!(run.decision().effective.lifecycle, Lifecycle::Suspended);
    run.advance(20_000);
    let resumed = run.now();
    transition(
        run.send([Signal::ResumeAutomatic]),
        Tier::Active,
        Cause::Resume,
    );
    let deadline = run.deadline();
    assert_eq!(deadline.at, resumed + 1_000);
    run.advance(500);
    run.send([Signal::ResumeAutomatic]);
    assert_eq!(run.deadline(), deadline);
    run.send_stamped(&[Observation {
        at: resumed - 1,
        signal: Signal::Lock(Some(true)),
    }]);
    assert_eq!(run.deadline(), deadline);
    let signals = context(false, Some(DisplayState::Off))
        .into_iter()
        .chain(run.idle_reads(power(60, 60), Some(false)))
        .chain([Signal::Load {
            generation: drowsy.load_generation,
            interval: 2_000,
            cores: Some(&QUIET),
        }]);
    transition(run.wake(signals), Tier::Away, Cause::Resume);
    assert_eq!(
        run.decision().effective.sampling,
        Sampling::Steady { interval: 5_000 }
    );
}

#[test]
fn interactive_resume_cancels_stabilization_and_clamps_idle() {
    let mut run = Run::default_run();
    run.startup(true, Some(DisplayState::Off), power(60, 60), Some(false));
    run.send([Signal::Suspend]);
    run.advance(9_000);
    let resumed = run.now();
    run.send([Signal::ResumeAutomatic]);
    let old = run.deadline();
    run.advance(500);
    let signals = [Signal::ResumeInteractive]
        .into_iter()
        .chain(context(false, Some(DisplayState::Off)))
        .chain(run.idle_reads(power(60, 60), Some(false)));
    transition(run.send(signals), Tier::Active, Cause::Resume);
    assert_eq!(run.deadline().at, resumed + 60_000);
    run.advance(500);
    assert!(run.machine.wake(&run.clock, old, &[]).is_none());
}

#[test]
fn probable_local_input_during_automatic_resume_skips_away() {
    let mut run = Run::default_run();
    run.send([Signal::Suspend]);
    run.advance(5_000);
    run.send([Signal::ResumeAutomatic]);
    let canceled = run.deadline();
    run.advance(100);
    run.send(context(false, Some(DisplayState::Off)).into_iter().chain([
        Signal::Power(Some(power(0, 0))),
        Signal::InputPulse(InputOrigin::ProbableLocal),
    ]));
    assert_eq!(run.decision().effective.tier, Tier::Active);
    assert!(run.decision().next_deadline.is_none());
    run.advance(900);
    assert!(run.machine.wake(&run.clock, canceled, &[]).is_none());
}

#[test]
fn shutdown_requires_confirmed_end_session_and_preserves_existing_yield() {
    let mut run = Run::default_run();
    run.startup(true, Some(DisplayState::Off), power(60, 60), Some(false));
    run.send([
        lease(LeaseAction::Acquire(key(1), LeaseKind::Bound)),
        Signal::Force(Target::Drowsy),
    ]);
    assert_eq!(
        run.send([Signal::QueryEndSession, Signal::EndSession(false)])
            .effective
            .tier,
        Tier::Drowsy
    );
    let shutdown = run.send([Signal::EndSession(true)]);
    transition(shutdown, Tier::Active, Cause::Shutdown);
    assert_eq!(shutdown.effective.display, DisplayPolicy::Yielded);
    assert_eq!(shutdown.effective.live_leases, 0);
    assert_eq!(shutdown.effective.manual_override, None);
    assert!(shutdown.next_deadline.is_none());
    assert_eq!(
        run.send([Signal::ResumeInteractive]).effective.lifecycle,
        Lifecycle::Shutdown
    );
}

#[test]
fn explicit_quit_cancels_manual_override_and_stops_deadlines() {
    let mut run = Run::default_run();
    run.startup(true, Some(DisplayState::Off), power(60, 60), Some(false));
    run.send([Signal::Force(Target::Away)]);
    let shutdown = run.send([Signal::Quit]);
    transition(shutdown, Tier::Active, Cause::Shutdown);
    assert_eq!(shutdown.effective.manual_override, None);
    assert!(shutdown.next_deadline.is_none());
}

#[test]
fn all_live_leases_yield_display_and_hold_local_takeover_until_last_release() {
    let mut run = Run::default_run();
    run.startup(false, Some(DisplayState::On), power(0, 0), Some(false));
    let first = lease(LeaseAction::Acquire(key(1), LeaseKind::Bound));
    let leased = run.send([first]);
    transition(leased, Tier::Away, Cause::LeaseAcquired);
    assert!(leased.effective.raw_input);
    assert!(leased.next_deadline.is_none());
    assert_eq!(leased.effective.display, DisplayPolicy::Yielded);
    assert_eq!(leased.effective.sampling, Sampling::Stopped);
    assert!(run.send([first]).transition.is_none());
    run.advance(1);
    run.send([Signal::Lock(Some(true))]);
    run.advance(1);
    let signals = [
        Signal::Lock(Some(false)),
        Signal::Presence(Some(UserPresence::Present)),
        tick(IDLE_TICK + 1, UPTIME + run.now(), InputOrigin::Unknown),
    ];
    let decision = run.send(signals);
    assert_eq!(decision.effective.tier, Tier::Away);
    assert!(decision.effective.raw_input);
    run.advance(1);
    let event = transition(
        run.send([
            Signal::InputPulse(InputOrigin::ProbableLocal),
            tick(IDLE_TICK + 2, UPTIME + run.now(), InputOrigin::Unknown),
        ]),
        Tier::Active,
        Cause::LocalInput,
    );
    assert_eq!(event.origin, Some(InputOrigin::ProbableLocal));
    run.advance(1);
    transition(
        run.send([lease(LeaseAction::Acquire(key(2), LeaseKind::Bound))]),
        Tier::Active,
        Cause::LeaseAcquired,
    );
    assert_eq!(run.decision().effective.live_leases, 2);
    run.send([lease(LeaseAction::Release(key(1)))]);
    assert_eq!(run.decision().effective.tier, Tier::Active);
    assert_eq!(run.decision().effective.display, DisplayPolicy::Yielded);
    let final_release = run.send([lease(LeaseAction::ProcessExited(key(2)))]);
    transition(final_release, Tier::Active, Cause::LeaseProcessExited);
    assert_eq!(final_release.effective.live_leases, 0);
    assert_eq!(final_release.effective.display, DisplayPolicy::Yielded);
    assert_eq!(run.deadline().at, run.now() + 2_000);
    let handoff = run.wake([]);
    assert_eq!(handoff.effective.display, DisplayPolicy::Baseline);
    assert_eq!(handoff.transition.unwrap().cause, Cause::LeaseHandoff);
    assert!(run.send([first]).transition.is_none());
}

#[test]
fn unbound_lease_renewal_is_scoped_bounded_and_ignores_stale_expiry_callback() {
    let mut run = Run::default_run();
    run.startup(true, Some(DisplayState::Off), power(0, 0), Some(false));
    run.send([lease(LeaseAction::Acquire(
        key(1),
        LeaseKind::Unbound { ttl_sec: None },
    ))]);
    let original = run.deadline();
    assert_eq!(original.at, 1_800_000);
    let foreign = LeaseKey {
        owner: 99,
        ..key(1)
    };
    run.advance(1_000);
    run.send([
        lease(LeaseAction::Renew(foreign, Some(u32::MAX))),
        lease(LeaseAction::Release(foreign)),
        lease(LeaseAction::ProcessExited(key(1))),
    ]);
    assert_eq!(run.deadline(), original);
    run.send([lease(LeaseAction::Renew(key(1), Some(u32::MAX)))]);
    assert_eq!(run.deadline().at, 14_401_000);
    run.advance(original.at - run.now());
    assert!(run.machine.wake(&run.clock, original, &[]).is_none());
    let decision = run.wake([]);
    transition(decision, Tier::Away, Cause::LeaseExpired);
    assert_eq!(decision.effective.display, DisplayPolicy::Yielded);
    assert_eq!(run.deadline().at, run.now() + 2_000);
}

#[test]
fn pause_disabled_and_manual_override_are_independent_of_live_lease_yield() {
    let mut run = Run::default_run();
    run.startup(false, Some(DisplayState::On), power(60, 60), Some(false));
    run.send([lease(LeaseAction::Acquire(
        key(1),
        LeaseKind::Unbound { ttl_sec: Some(1) },
    ))]);
    assert_eq!(run.deadline().at, 60_000);
    let forced = run.send([Signal::Force(Target::Drowsy)]);
    transition(forced, Tier::Drowsy, Cause::ForceDrowsy);
    assert!(forced.effective.throttles_stream);
    assert_eq!(forced.effective.display, DisplayPolicy::Yielded);
    let paused = run.send([Signal::Gate(Gate::Paused), Signal::Force(Target::Drowsy)]);
    transition(paused, Tier::Active, Cause::PolicyPaused);
    assert_eq!(paused.effective.manual_override, None);
    assert_eq!(paused.effective.live_leases, 1);
    assert_eq!(paused.effective.sampling, Sampling::Stopped);
    assert_eq!(paused.effective.display, DisplayPolicy::Yielded);
    let disabled = run.send([Signal::Gate(Gate::Disabled)]);
    transition(disabled, Tier::Active, Cause::PolicyDisabled);
    assert_eq!(disabled.effective.gate, Gate::Disabled);
    assert_eq!(disabled.effective.display, DisplayPolicy::Yielded);
    let expired = run.wake([]);
    transition(expired, Tier::Active, Cause::LeaseExpired);
    assert_eq!(expired.effective.live_leases, 0);
    assert!(expired.next_deadline.is_none());
}

#[test]
fn bound_lease_manual_takeover_and_suspend_have_no_ttl() {
    let mut run = Run::default_run();
    run.startup(false, Some(DisplayState::On), power(0, 0), Some(false));
    run.send([lease(LeaseAction::Acquire(key(1), LeaseKind::Bound))]);
    let takeover = run.send([lease(LeaseAction::LocalTakeover)]);
    transition(takeover, Tier::Active, Cause::LeaseOverridden);
    assert!(takeover.next_deadline.is_none());
    run.send([Signal::Force(Target::Away)]);
    let stopped = run.send([Signal::Suspend]);
    assert_eq!(stopped.effective.live_leases, 0);
    assert_eq!(stopped.effective.manual_override, None);
    assert!(stopped.next_deadline.is_none());
}

#[test]
fn passive_yield_overrides_manual_debug_and_coexists_with_leases() {
    let mut run = Run::default_run();
    run.startup(true, Some(DisplayState::Off), power(60, 60), Some(false));
    run.send([
        lease(LeaseAction::Acquire(key(1), LeaseKind::Bound)),
        Signal::Force(Target::Drowsy),
    ]);
    let passive = run.send([Signal::SessionAccess(SessionAccess::OtherLocalConsole)]);
    transition(passive, Tier::Active, Cause::OtherSession);
    assert_eq!(passive.effective.manual_override, Some(Target::Drowsy));
    assert_eq!(passive.effective.live_leases, 1);
    assert_eq!(passive.effective.display, DisplayPolicy::Yielded);
    assert_eq!(passive.effective.sampling, Sampling::Stopped);
    let readonly = run.send([Signal::SessionAccess(SessionAccess::ReadOnly)]);
    assert_eq!(readonly.effective.tier, Tier::Away);
    assert_eq!(readonly.effective.display, DisplayPolicy::Yielded);
    run.send([Signal::ReleaseOverride]);
    assert_eq!(run.decision().effective.manual_override, None);
}

#[test]
fn manual_override_holds_against_local_input_rdp_and_load_and_expiry_restarts_dwell() {
    let mut run = Run::new(Parameters {
        manual_override_ttl_sec: 300,
        ..Parameters::default()
    });
    run.startup(true, Some(DisplayState::Off), power(60, 60), Some(false));
    let old_load = run.quiet_for(115).load_generation;
    let forced = run.send([Signal::Force(Target::Drowsy)]);
    assert_eq!(forced.effective.display, DisplayPolicy::Held);
    assert_eq!(forced.effective.sampling, Sampling::Stopped);
    assert_eq!(run.deadline().at, run.now() + 300_000);
    run.advance(1);
    run.send([
        Signal::Lock(Some(false)),
        Signal::InputPulse(InputOrigin::ProbableLocal),
        Signal::Load {
            generation: old_load,
            interval: 2_000,
            cores: Some(&[100.0]),
        },
    ]);
    assert_eq!(run.decision().effective.tier, Tier::Drowsy);
    run.send([Signal::Rdp(Some(true))]);
    assert_eq!(run.decision().effective.tier, Tier::Drowsy);
    run.send([Signal::Rdp(Some(false)), Signal::Lock(Some(true))]);
    transition(run.wake([]), Tier::Away, Cause::OverrideExpired);
    assert_eq!(run.quiet_for(115).effective.tier, Tier::Away);
    transition(
        run.load(5_000, 5_000, Some(&QUIET)),
        Tier::Drowsy,
        Cause::LowLoad,
    );
}

#[test]
fn manual_release_and_restart_do_not_inherit_a_forced_tier() {
    let mut run = Run::default_run();
    run.startup(false, Some(DisplayState::On), power(0, 0), Some(false));
    transition(
        run.send([Signal::Force(Target::Away)]),
        Tier::Away,
        Cause::ForceAway,
    );
    transition(
        run.send([Signal::ReleaseOverride]),
        Tier::Active,
        Cause::OverrideReleased,
    );
    assert!(run.decision().next_deadline.is_none());
    run.send([Signal::Force(Target::Drowsy)]);
    let mut restarted = Run::default_run();
    let decision = restarted.startup(false, Some(DisplayState::On), power(0, 0), Some(false));
    assert_eq!(decision.effective.tier, Tier::Active);
    assert_eq!(decision.effective.manual_override, None);
}

#[test]
fn drowsy_dwell_requires_continuous_fresh_quiet_samples_while_away() {
    let mut run = Run::default_run();
    let start = run.startup(true, Some(DisplayState::Off), power(0, 0), Some(false));
    assert_eq!(start.effective.tier, Tier::Away);
    assert_eq!(run.quiet_for(115).effective.tier, Tier::Away);
    assert_eq!(
        run.load(12_000, 5_000, Some(&QUIET)).effective.tier,
        Tier::Away
    );
    assert_eq!(run.quiet_for(115).effective.tier, Tier::Away);
    transition(
        run.load(5_000, 5_000, Some(&QUIET)),
        Tier::Drowsy,
        Cause::LowLoad,
    );
}

#[test]
fn load_exit_confirms_single_busy_logical_core_and_preserves_display_policy() {
    let mut run = Run::default_run();
    run.startup(true, Some(DisplayState::Off), power(0, 0), Some(false));
    let drowsy = run.quiet_for(120);
    let mut busy = [0.0; 32];
    busy[12] = 90.0;
    let decision = run.load(2_000, 2_000, Some(&busy));
    assert_eq!(decision.effective.tier, Tier::Drowsy);
    assert_eq!(run.deadline().at, run.now() + 1_000);
    assert_eq!(run.deadline().purpose, DeadlinePurpose::LoadConfirmation);
    assert_eq!(run.load(0, 1_000, Some(&busy)).effective.tier, Tier::Drowsy);
    assert_eq!(
        run.load(999, 1_000, Some(&busy)).effective.tier,
        Tier::Drowsy
    );
    let away = run.load(1, 1_000, Some(&busy));
    transition(away, Tier::Away, Cause::SustainedLoad);
    assert_eq!(away.effective.display, drowsy.effective.display);
    assert_eq!(
        away.effective.sampling,
        Sampling::Steady { interval: 10_000 }
    );
    assert_eq!(run.quiet_for(235).effective.tier, Tier::Away);
    transition(
        run.load(5_000, 5_000, Some(&QUIET)),
        Tier::Drowsy,
        Cause::LowLoad,
    );
}

#[test]
fn ssh_is_load_evidence_and_busy_core_equivalents_detect_distributed_work() {
    let mut run = Run::new(Parameters {
        load_exit_confirm_samples: 1,
        ..Parameters::default()
    });
    run.startup(true, Some(DisplayState::Off), power(0, 0), Some(false));
    transition(run.quiet_for(120), Tier::Drowsy, Cause::LowLoad);
    // The same aggregate as QUIET and each core below the single-core exit threshold.
    let mut busy = [0.0; 32];
    busy[..3].fill(30.0);
    let decision = run.load(2_000, 2_000, Some(&busy));
    transition(decision, Tier::Away, Cause::SustainedLoad);
    assert!(decision.next_deadline.is_none());
}

#[test]
fn aggregate_exit_and_midband_hysteresis_have_independent_roles() {
    let mut run = Run::new(Parameters {
        load_exit_confirm_samples: 1,
        drowsy_exit_busy_cores: 4.0,
        ..Parameters::default()
    });
    run.startup(true, Some(DisplayState::Off), power(0, 0), Some(false));
    let mut midpoint = [0.0; 8];
    midpoint[0] = 35.0;
    assert_eq!(
        run.load(0, 5_000, Some(&midpoint)).effective.tier,
        Tier::Away
    );
    assert_eq!(
        run.load(120_000, 5_000, Some(&midpoint)).effective.tier,
        Tier::Away
    );
    run.advance(1);
    run.quiet_for(120);
    assert_eq!(
        run.load(2_000, 2_000, Some(&midpoint)).effective.tier,
        Tier::Drowsy
    );
    transition(
        run.load(2_000, 2_000, Some(&[20.0; 8])),
        Tier::Away,
        Cause::SustainedLoad,
    );
}

#[test]
fn stale_or_invalid_load_exits_immediately_without_confirmation() {
    for invalid in [None, Some(&[][..]), Some(&[f64::NAN][..])] {
        let mut run = Run::default_run();
        run.startup(true, Some(DisplayState::Off), power(0, 0), Some(false));
        run.quiet_for(120);
        transition(
            run.load(1, 2_000, invalid),
            Tier::Away,
            Cause::LoadUnavailable,
        );
    }
    let mut run = Run::default_run();
    run.startup(true, Some(DisplayState::Off), power(0, 0), Some(false));
    run.quiet_for(120);
    run.load(2_000, 2_000, Some(&QUIET));
    assert_eq!(run.deadline().at, run.now() + 6_000);
    transition(run.wake([]), Tier::Away, Cause::StaleEvidence);
}

#[test]
fn repeated_sampler_expiry_backs_off_and_restarts_quiet_dwell() {
    let mut run = Run::default_run();
    run.startup(true, Some(DisplayState::Off), power(0, 0), Some(false));
    assert_eq!(run.quiet_for(120).effective.tier, Tier::Drowsy);
    let first = run.wake([]);
    transition(first, Tier::Away, Cause::StaleEvidence);
    assert_eq!(
        first.effective.sampling,
        Sampling::Steady { interval: 5_000 }
    );

    let drowsy = run.quiet_for(120);
    assert_eq!(drowsy.effective.tier, Tier::Drowsy);
    let expiry = run.deadline().at;
    // A valid read arriving at expiry cannot bridge the stale interval.
    let away = run.load(expiry - run.now(), 2_000, Some(&QUIET));
    transition(away, Tier::Away, Cause::StaleEvidence);
    assert_eq!(away.effective.sampling, Sampling::Stopped);
    let retry = run.deadline();
    assert_eq!(retry.at, run.now() + 15_000);
    assert_eq!(retry.purpose, DeadlinePurpose::Reconcile);

    let early = run.load(14_999, 5_000, Some(&QUIET));
    assert_eq!(early.effective.sampling, Sampling::Stopped);
    assert_eq!(early.next_deadline, Some(retry));
    let resumed = run.wake([]);
    assert_eq!(resumed.effective.tier, Tier::Away);
    assert_eq!(
        resumed.effective.sampling,
        Sampling::Steady { interval: 5_000 }
    );
    run.send([Signal::Load {
        generation: drowsy.load_generation,
        interval: 5_000,
        cores: Some(&QUIET),
    }]);
    assert_eq!(run.quiet_for(115).effective.tier, Tier::Away);
    transition(
        run.load(5_000, 5_000, Some(&QUIET)),
        Tier::Drowsy,
        Cause::LowLoad,
    );
}

#[test]
fn repeated_sampler_failures_back_off_exponentially_until_the_cap() {
    let mut run = Run::default_run();
    run.startup(true, Some(DisplayState::Off), power(0, 0), Some(false));
    run.quiet_for(120);
    transition(run.load(1, 2_000, None), Tier::Away, Cause::LoadUnavailable);

    for delay in [15_000, 30_000, 60_000, 120_000, 120_000] {
        let failing = run.load(1, 5_000, Some(&[]));
        assert_eq!(failing.effective.tier, Tier::Away);
        assert_eq!(failing.effective.sampling, Sampling::Stopped);
        assert_eq!(run.deadline().at, run.now() + delay);
        assert_eq!(
            run.wake([]).effective.sampling,
            Sampling::Steady { interval: 5_000 }
        );
    }

    transition(run.quiet_for(120), Tier::Drowsy, Cause::LowLoad);
    for _ in 0..150 {
        assert_eq!(
            run.load(2_000, 2_000, Some(&QUIET)).effective.tier,
            Tier::Drowsy
        );
    }
    let first = run.load(1, 2_000, None);
    transition(first, Tier::Away, Cause::LoadUnavailable);
    assert_eq!(
        first.effective.sampling,
        Sampling::Steady { interval: 5_000 }
    );
}

#[test]
fn missed_confirmation_expires_once_and_quiet_cancels_confirmation() {
    let mut run = Run::default_run();
    run.startup(true, Some(DisplayState::Off), power(0, 0), Some(false));
    run.quiet_for(120);
    run.load(2_000, 2_000, Some(&[100.0]));
    let confirm = run.deadline();
    run.load(500, 2_000, Some(&QUIET));
    assert_eq!(
        run.decision().effective.sampling,
        Sampling::Steady { interval: 2_000 }
    );
    run.advance(500);
    assert!(run.machine.wake(&run.clock, confirm, &[]).is_none());
    run.load(1_500, 2_000, Some(&[100.0]));
    assert_eq!(run.wake([]).effective.tier, Tier::Drowsy);
    assert_eq!(run.deadline().purpose, DeadlinePurpose::Reconcile);
    transition(run.wake([]), Tier::Away, Cause::StaleEvidence);
}

#[test]
fn stale_power_or_cross_session_evidence_disallows_automatic_drowsy() {
    for signal in [
        Signal::Power(None),
        Signal::SessionAccess(SessionAccess::Unknown),
    ] {
        let mut run = Run::default_run();
        run.startup(true, Some(DisplayState::Off), power(0, 0), Some(false));
        run.quiet_for(120);
        run.advance(1);
        let away = run.send([signal]);
        transition(away, Tier::Away, Cause::StaleEvidence);
        assert_eq!(away.effective.sampling, Sampling::Stopped);
    }
}

#[test]
fn required_failures_cool_down_then_trip_and_manual_retry_requires_verification() {
    let mut run = Run::default_run();
    run.startup(true, Some(DisplayState::Off), power(0, 0), Some(false));
    for attempt in 1..=3 {
        run.quiet_for(120);
        let failed = run.apply(ApplyOutcome::RequiredTransientFailure);
        transition(failed, Tier::Away, Cause::ApplyFailed);
        assert_eq!(failed.effective.sampling, Sampling::Stopped);
        if attempt < 3 {
            assert_eq!(run.deadline().at, run.now() + 300_000);
            assert_eq!(
                run.wake([]).effective.sampling,
                Sampling::Steady { interval: 5_000 }
            );
        }
    }
    assert!(run.decision().next_deadline.is_none());
    assert_eq!(
        run.send([Signal::Force(Target::Drowsy)]).effective.tier,
        Tier::Away
    );
    run.advance(300_000);
    transition(
        run.send([Signal::Force(Target::Drowsy)]),
        Tier::Drowsy,
        Cause::ForceDrowsy,
    );
    run.apply(ApplyOutcome::Verified);
    run.send([Signal::ReleaseOverride]);
    transition(run.quiet_for(120), Tier::Drowsy, Cause::LowLoad);
    run.apply(ApplyOutcome::RequiredTransientFailure);
    assert_eq!(run.deadline().at, run.now() + 300_000);
}

#[test]
fn structural_failure_does_not_retry_until_capability_context_changes() {
    let mut run = Run::default_run();
    run.startup(true, Some(DisplayState::Off), power(0, 0), Some(false));
    run.quiet_for(120);
    transition(
        run.apply(ApplyOutcome::RequiredStructuralFailure),
        Tier::Away,
        Cause::ApplyFailed,
    );
    assert!(run.decision().next_deadline.is_none());
    assert_eq!(
        run.send([Signal::Force(Target::Drowsy)]).effective.tier,
        Tier::Away
    );
    run.send([Signal::ReleaseOverride]);
    run.send([Signal::Lock(Some(false))]);
    run.send([Signal::Lock(Some(true))]);
    assert_eq!(run.decision().effective.sampling, Sampling::Stopped);
    run.send([Signal::ApplyContextChanged]);
    assert_eq!(
        run.decision().effective.sampling,
        Sampling::Steady { interval: 5_000 }
    );
}

#[test]
fn apply_and_load_races_cannot_override_a_local_wake_or_new_generation() {
    let mut run = Run::default_run();
    run.startup(true, Some(DisplayState::Off), power(0, 0), Some(false));
    let drowsy = run.quiet_for(120);
    run.advance(1);
    let late = Signal::Apply {
        generation: drowsy.compute_generation,
        outcome: ApplyOutcome::RequiredStructuralFailure,
    };
    transition(
        run.send([late, Signal::Lock(Some(false))]),
        Tier::Active,
        Cause::SessionUnlocked,
    );
    run.advance(1);
    run.send([Signal::Lock(Some(true)), late]);
    assert_eq!(
        run.decision().effective.sampling,
        Sampling::Steady { interval: 5_000 }
    );
    transition(run.quiet_for(120), Tier::Drowsy, Cause::LowLoad);
    assert_eq!(run.send([late]).effective.tier, Tier::Drowsy);
}

#[test]
fn section_bounds_and_hysteresis_margins_match_the_tiers_contract() {
    for invalid in [
        Parameters {
            away_idle_override_sec: Some(59),
            ..Parameters::default()
        },
        Parameters {
            away_idle_override_sec: Some(7_201),
            ..Parameters::default()
        },
        Parameters {
            drowsy_dwell_sec: 29,
            ..Parameters::default()
        },
        Parameters {
            drowsy_dwell_sec: 3_601,
            ..Parameters::default()
        },
        Parameters {
            drowsy_exit_core_pct: 34,
            ..Parameters::default()
        },
        Parameters {
            drowsy_exit_total_pct: 14,
            ..Parameters::default()
        },
        Parameters {
            drowsy_exit_busy_cores: 0.74,
            ..Parameters::default()
        },
        Parameters {
            drowsy_enter_busy_cores: f64::NAN,
            ..Parameters::default()
        },
        Parameters {
            load_exit_confirm_samples: 0,
            ..Parameters::default()
        },
        Parameters {
            drowsy_sample_interval_sec: 6,
            ..Parameters::default()
        },
        Parameters {
            resume_stabilize_ms: 499,
            ..Parameters::default()
        },
    ] {
        assert!(Settings::try_from(invalid).is_err());
    }
    assert!(
        Settings::try_from(Parameters {
            away_idle_override_sec: Some(7_200),
            drowsy_dwell_sec: 3_600,
            drowsy_exit_core_pct: 35,
            drowsy_exit_total_pct: 15,
            drowsy_exit_busy_cores: 0.75,
            ..Parameters::default()
        })
        .is_ok()
    );
}

#[test]
fn balanced_nominal_phase_sweep_confirms_busy_core_within_five_seconds() {
    // Ideal steady-window averages precede the first crossing. Once the engine
    // asks for confirmation, the one-second window is entirely under load.
    for utilization in [60.0, 100.0] {
        for phase in (0..2_000).step_by(25) {
            let mut run = Run::default_run();
            run.startup(true, Some(DisplayState::Off), power(0, 0), Some(false));
            run.quiet_for(120);
            let started = run.now() + phase;
            let mut cores = [0.0; 32];
            cores[0] = utilization * (2_000 - phase) as f64 / 2_000.0;
            run.load(2_000, 2_000, Some(&cores));
            if run.deadline().purpose != DeadlinePurpose::LoadConfirmation {
                cores[0] = utilization;
                run.load(2_000, 2_000, Some(&cores));
            }
            assert_eq!(run.deadline().purpose, DeadlinePurpose::LoadConfirmation);
            assert_eq!(run.deadline().at, run.now() + 1_000);
            cores[0] = utilization;
            let generation = run.decision().load_generation;
            run.advance(1_000);
            let decision = run.wake([Signal::Load {
                generation,
                interval: 1_000,
                cores: Some(&cores),
            }]);
            let exited = transition(decision, Tier::Away, Cause::SustainedLoad);
            assert!(exited.at - started <= 5_000);
        }
    }
}

#[test]
fn stable_drowsy_stay_clears_early_exit_backoff() {
    let mut run = Run::new(Parameters {
        load_exit_confirm_samples: 1,
        ..Parameters::default()
    });
    run.startup(true, Some(DisplayState::Off), power(0, 0), Some(false));
    run.quiet_for(120);
    run.load(2_000, 2_000, Some(&[100.0]));
    run.quiet_for(240);
    for _ in 0..150 {
        assert_eq!(
            run.load(2_000, 2_000, Some(&QUIET)).effective.tier,
            Tier::Drowsy
        );
    }
    run.load(2_000, 2_000, Some(&[100.0]));
    transition(run.quiet_for(120), Tier::Drowsy, Cause::LowLoad);
}

#[test]
fn delayed_load_from_before_away_or_older_than_the_last_sample_is_ignored() {
    let mut run = Run::default_run();
    run.startup(false, Some(DisplayState::On), power(0, 0), Some(false));
    run.advance(10);
    let away = run.send([Signal::Lock(Some(true))]);
    run.advance(5_000);
    run.load(0, 5_000, Some(&QUIET));
    run.send_stamped(&[
        Observation {
            at: 9,
            signal: Signal::Load {
                generation: away.load_generation,
                interval: 5_000,
                cores: None,
            },
        },
        Observation {
            at: 4_999,
            signal: Signal::Load {
                generation: away.load_generation,
                interval: 5_000,
                cores: None,
            },
        },
    ]);
    transition(run.quiet_for(120), Tier::Drowsy, Cause::LowLoad);
}
