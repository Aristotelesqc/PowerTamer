# RenderRail design direction

**Status:** initial scope and visual direction recorded from owner discussions, not a completed design system, an approved new dependency, or an ADR. Define concrete tokens and component rules in reviewed slices when the tooling UI requires them. This document does not retroactively require a restyle of the current gallery.

## Scope

This document concerns RenderRail's own chrome, inspector, controls, diagnostics, history, annotation affordances and overlays. The host's [DESIGN.md](../../../DESIGN.md) governs its actual application components, including those displayed inside the gallery, Lab or inspected viewport. The host design contracts remain the rules that RenderRail evaluates. Shared engineering, accessibility, localization, CSS architecture, CSP, Trusted Types, mock isolation, security and review rules in [AGENTS.md](../../../AGENTS.md), [apps/ui/AGENTS.md](../AGENTS.md) and accepted ADRs are unchanged. No exception to an accepted architecture rule is granted here.

## Visual identity

[Material 3](https://m3.material.io/) is the owner's chosen reference (2026-12-13) for a distinct, general-purpose desktop tooling language: minimalist, elegant and sober, with standard motion and no excess ornament, for large PC screens only and never mobile-first. Adapt it for dense developer workflows. Favor compact, legible and restrained surfaces, clear semantic state colors, consistent typography and iconography, and appropriate interaction affordances. Keep the real application the center of attention. Do not reproduce mobile sizing, excessive rounding or large controls. Start with a lean set of namespaced tooling tokens (surface, text, border and semantic diagnostic roles) and simple host-compatible controls; add reusable tooling primitives as real needs warrant them. Measured, failing, unavailable and advisory states must remain distinguishable. Concrete typography, sizes, colors, radii, tokens, motion, icon set and component designs remain to be explored and reviewed; there is no frozen palette or Material UI library adoption.

## Foundations and interaction

- Define and own RenderRail-specific tokens and primitives separately from host tokens. Use independent light/dark/system tooling appearance where appropriate; changing that theme must not change the host's theme, text scale or rendering context.
- Make selection, inspection, annotation and sandbox modes unambiguous. Preserve normal input except where an explicitly active tooling operation needs it; provide an obvious escape/reset. Distinguish measured geometry, advisory observations, unavailable data, contract failures, simulated data, temporary edits and accepted references in more than color alone.
- Support keyboard/focus, accessible names/states, contrast and reduced motion; verify representative tooling states. Use RenderRail's own geometry and inspection engine on tooling fixtures without recursive embedding. Avoid accidental layout shifts from feedback, toggling overlays or selection.
- Make the application viewport independent from opening or resizing the chrome; any deliberate viewport, theme, locale or scale change is explicit. Keep clean render evidence separate from annotated/sandbox captures. Do not replace the permanent mock/profile identity required by ADR 0022 with an optional tooling overlay.
- Reuse the host-compatible Svelte/TypeScript/CSS stack and dependencies; isolate tooling styles, tokens, font choices, resets, focus/event handling and theme state in both directions. The generic core remains host- and framework-independent. Do not add a second runtime, a Material component package or a blanket CSS exception for visual identity. The eventual isolation topology is unchosen and must be proven in the real host; use the normal ADR process if it changes an accepted architectural invariant.

## First tokens and chrome (#323)

The first slice ([#323](https://github.com/Aristotelesqc/PowerTamer/issues/323)) proposes a lean token set in [`tokens.css`](tokens.css), open to review and change in later slices: tonal neutral surfaces and one restrained accent derived from a Material 3 baseline palette, written with `light-dark()` so the tools theme is the workbench root's `color-scheme`; the system UI font at a compact 12–14 px scale; a 4 px spacing grid, 4 and 8 px radii, 28 px controls and a 48 px toolbar; one 150 ms standard easing, removed under reduced motion. Every token is `--rr-` namespaced and declared on `.rr-workbench`, never on `:root`, and every rule in [`workbench.css`](workbench.css) is scoped under that root. The inspected render stays in its own frame, so neither side's styles reach the other. Toggles reserve the space of their state marks so switching a layer causes no layout shift; the frame's own `color-scheme` follows the preview theme, not the tools theme.

## Incremental design work

Develop the tooling visual foundations and patterns from concrete use, with owner review for substantial new workflows and independent critical review under AGENTS.md. Keep current host work independent; no directory migration, restyle or broad tooling project is required by this document. [VISION.md](VISION.md) gives the long-term design-in-the-loop goals and workbench sketches; it is not a substitute for the scoped design rules above.
