# ADR 0023: `powertamer-ui` is the main application interface

- Status: accepted
- Date: 2026-12-11
- Accepted: 2026-12-12
- Partially supersedes: the Context of [ADR 0001](0001-ui-stack.md#context), where it describes
  `powertamer-ui` as "the settings window" that "must look like Windows 11 Settings"
- Builds on: [ADR 0001](0001-ui-stack.md), [ADR 0017](0017-icon-sources.md)
- Issues: #198 (information architecture), #189

## Context

ADR 0001 defined `powertamer-ui` as the settings window: started on demand, fully closed with the
window, no logic of its own, styled like Windows 11 Settings. The product has outgrown that
description. The window shows live status and telemetry, and will host profiles, process rules,
monitors, CPU, GPU and cooling spaces, and diagnostics. Calling it a settings window, and using
Windows Settings as the layout model for every page, no longer fits a dashboard, a curve editor or
a rule manager. The spec, DESIGN.md and AGENTS.md repeat the "settings window" wording.

This decision changes a definition, not an architecture. The navigation, page groupings and
control placement are product UX and stay out of ADRs: they live in DESIGN.md and linked design
briefs, where the owner revises them after hands-on exploration.

## Decision

1. **Main interface.** `powertamer-ui` is PowerTamer's shared main application interface, not a
   settings-only window. It remains one Tauri 2 and Svelte 5 window, started on demand (from the
   tray or by starting PowerTamer again), and its process ends when the window closes.
2. **Unchanged.** Every row of ADR 0001's Decision (as amended by ADR 0017), the thin-client rule
   (no logic of its own, the UI's Rust side as the only pipe client), core authority over
   authorization, persistence and system actions, offline operation, the CSP and accessibility
   requirements, and spec principle 9 (the on-demand window as an irremovable part) stand.
3. **Visual language.** Fluent 2 and WinUI 3 remain the visual and component language. The Windows
   Settings app is a pattern for application preferences, not a universal layout template: other
   page kinds follow the patterns in DESIGN.md.
4. **Where UX lives.** Information architecture, navigation, page patterns and owner-approved
   interactions are decided in DESIGN.md and design briefs. Functional requirements stay in
   spec.md. A change that would alter a runtime boundary, protocol, ownership or security rule
   still needs its own ADR.

## Rejected

- **Encoding the navigation tree in the ADR.** It would make every layout revision an
  architectural decision and slow design exploration, against the owner's direction on #198.
- **A second UI process or a separate dashboard executable.** One on-demand window keeps the
  resource goal of ADR 0001 and the single pipe client.
- **Leaving ADR 0001 as is.** Agents read "settings window" as a constraint on scope and layout.

## Consequences

- Wording is aligned with this acceptance: [spec.md](../spec.md#architecture) (Architecture table,
  principle 9), DESIGN.md (title, Overview) and the Settings window section of
  [AGENTS.md](../../apps/ui/AGENTS.md#settings-window-powertamer-ui) say main interface or application
  window; add the note to ADR 0001; update the index and the digest.
- Nothing in code or behaviour changes.
