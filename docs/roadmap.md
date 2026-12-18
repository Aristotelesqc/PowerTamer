# Product roadmap and first-release direction

**Status:** provisional working direction, 2026-12-18. Subject to change as the product is built and used.

## Product ambition

The owner's current ambition for the first main-line product generation (working target:
`v0.1`) is a genuinely functional, coherent Windows application, suitable for everyday
use on supported hardware. The initial product should do meaningful work through its
ordinary user-facing workflows rather than consist primarily of prototypes, mock data,
or settings that have no effect.

The preference is for the releases immediately following that generation to concentrate
on reliability, usability, performance, compatibility and fine-tuning, without routinely
requiring substantial additions to the modules already shipped. This is a direction,
not a freeze: real usage can reveal gaps that warrant substantial changes.

## Candidate product coverage

The following is a proposed working map of outcomes for discussing first-release scope.
It is neither a committed feature list nor an acceptance checklist. Depth, sequencing
and inclusion can change independently for each module.

| Area | Candidate outcome |
|---|---|
| Core and Tiers | Real observation and deterministic tier transitions; policies applied and restored predictably, with ownership and explanations. |
| Home and tray | Useful live status, clear reasons for current behavior and access to routine controls. |
| Keep-awake | Reliable real power requests and the agreed user-facing keep-awake workflows, with Windows and other tools' ownership respected. |
| Monitors | Practical per-monitor management and protection on qualified hardware, including honest capability reporting and recovery. |
| Processor | Useful real CPU power management and per-process rules, within the agreed ownership and support boundaries. |
| Graphics | Useful supported GPU observation and policy control; unsupported devices and operations are explicit. |
| Cooling | Meaningful sensor and fan workflows with a real engine and qualified hardware control, subject to safety, watchdog and fallback requirements. |
| Lighting | Useful real profile automation and restoration where a supported OpenRGB integration is available. |
| Profiles | A coherent way to configure, apply and understand the policies included in the product. |
| Settings and lifecycle | Working preferences, install/startup/quit/uninstall and the applicable release/update paths, with trustworthy feedback and recovery. |

A supported, narrower workflow is preferable to an apparently complete screen whose
controls silently do nothing. Optional modules may be disabled or omitted, and
unsupported operations must not pretend to work. Broad hardware coverage, advanced
tuning and every backlog request are not implied by the above.

Mock implementations, graphical explorations and partial slices remain legitimate
development tools on `dev`. Their integration can advance independently of engine
work; it does not demonstrate that a real workflow is ready for promotion or release.

## How this document evolves

- Revisit this direction as the application takes shape, especially after integrated
  dogfooding and real hardware validation. The scope is expected to evolve during development.
- Use the [issue backlog](https://github.com/Aristotelesqc/PowerTamer/issues) for actionable
  work, acceptance criteria and progress. Do not duplicate issue status here.
- The [specification](spec.md) and accepted ADRs remain authoritative for product contracts
  and architectural decisions. This document does not grant exceptions to their requirements.
- The owner determines release scope, priorities, milestones, version and timing. At the
  owner's request, the existing `v0.1.0` milestone can be re-triaged against the then-current
  scope; this document does not assign tickets to it or change priorities.
- Under [ADR 0021](adr/0021-dev-before-first-release.md), a verified `dev` to `main`
  dogfood promotion remains separate from an official release. Neither promotion nor
  publication is authorized by this roadmap. Existing packaging, signing, validation
  and approval rules remain in force.
