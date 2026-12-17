# ADR 0033: Display-off priority for lighting rules

- Status: proposed
- Date: 2026-12-17
- Builds on: [ADR 0032](0032-openrgb-lighting-rules.md), [ADR 0004](0004-tier-state-machine.md),
  [ADR 0014](0014-profiles.md)
- Amends: [ADR 0032](0032-openrgb-lighting-rules.md#4-resolution) §4 (priority between triggers)
- Issues: #70

## Context

ADR 0032 resolves one lighting target from the active rules but leaves open which trigger wins
when several are active. The first use case is a PC left on overnight: the displays go off and
the lights must go off with them, whatever else PowerTamer is doing. The tier can change while
the displays are off, and lock or suspend events can arrive in any order.

## Decision

1. **`display_off` outranks every other lighting trigger.** While Windows reports the console
   display state as `Off` and a `display_off` rule exists, its profile is the target. Tier,
   profile and lock changes during that time update the remembered state but send no command.
2. **Display `On` recomputes, it does not blindly return to the base profile.** When the state
   becomes `On`, the target is resolved again from the remaining active rules (for example a
   `Drowsy` rule that is still active), falling back to the base profile only when none is.
3. **`Dimmed` is not `Off`.** It changes nothing: if the displays were off, the off state and its
   target are kept until the state becomes `On`, whatever other trigger resolves meanwhile.
4. **Only the Windows console display signal counts.** A monitor that PowerTamer itself powers
   off over DDC/CI under ADR 0004 is not this signal. Whether Windows reports `Off` then is to
   be measured. A `tier` rule could cover that case later, but tiers are not yet testable in
   the interface, so that case is not covered by the first slice.
5. **Unknown state at start.** Until startup reconciliation (ADR 0004) gives a display state,
   nothing is sent. The first resolution uses that state.
6. **Quit and disable still restore.** The final base-profile load of ADR 0032 §6 applies even if
   the display is off at that moment, because PowerTamer no longer holds the rule that justified
   the change.
7. **Order of other triggers.** Among `tier`, `profile` and `session_locked`, the manual or
   specific selection wins, then the active tier rule, then the lock rule, following ADR 0014 §2.
   The owner can change this order only through a later decision.

## Worked example (no flicker, testable)

Rules: display-off loads `N`; a tier rule for `Drowsy` loads `D`; base profile `B`. Start: displays
on, tier `Active`, nothing loaded by PowerTamer.

| Event | Resolved target | Command sent |
|---|---|---|
| Console display state `Off` | `N` (display-off wins) | load `N` (1) |
| `Dimmed` | unchanged: Dimmed does not clear the off state | none |
| Tier becomes `Drowsy` | still `N` (display-off outranks the tier rule) | none |
| Console display state `On` | `D` (the tier rule still active) | load `D` (2) |

Two commands in total, and `N` is loaded exactly once. If the tier had not changed, `On` would load
`B` (one command, same count). A command that fails is retried at the next event and the target is
not considered loaded (ADR 0032 §5).

## Consequences

- No flicker: the lights go off once when the displays go off and come back once when they wake.
- The lock rule can never turn lights on over a sleeping display.
- Item 4 leaves a gap in the first slice: lights stay on if only DDC/CI powers the screens off. Measure it
  (issue #70) before relying on it.
