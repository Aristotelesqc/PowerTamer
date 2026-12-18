# PowerTamer product vision notes

Status: Exploratory owner discussion. Not an ADR or implementation mandate.

PowerTamer aims for an always-available Windows desktop operating at the lowest practical power and noise without entering OS sleep. It should preserve remote access and background computation. Active, Away and Drowsy remain governed by existing ADRs.

The user wants configurable tradeoffs between instantaneous power, total energy, heat, noise, latency and maximum performance. Peak watts do not imply proportional compute gains; reduced power may be preferable even if work takes longer. Maximum validated performance should remain available when needed.

Future, unapproved exploration: optional CPU and GPU voltage/frequency tuning and undervolting via supported hardware interfaces; user-selected benchmark-only, stability-only or combined characterization; measurable comparisons of configurations; user-defined acceptability thresholds; Pareto tradeoffs; tests recording workload, settings, temperatures, performance, power, errors and environment. Passing tests is evidence within scope, not proof of universal stability. Experimental settings need safe fallback, especially where crashes preclude in-process restoration. Any hardware control needs a dedicated feasibility study and ADR.

The deterministic engine should enforce safety, consent, ownership and the application of previously qualified configurations. AI or statistical analysis may guide test selection but should not bypass safety decisions. The objective is cross-module orchestration, not simply copying individual utilities.

Long-term documentation: README as product overview and basic quick start once actual workflows ship; later user wiki with function explanations, menu guides, screenshots and troubleshooting; technical ADRs and specifications remain the sources of truth. The owner is the architect and coding agents handle much of the implementation.

Open questions: workload urgency and tolerance; supported tuning interfaces; appropriate test suites; expressing uncertainty; handling changed firmware/drivers/cooling; recovery after crashes; distinguishing S0 low-power operation from Windows sleep. Future conversations may expand and correct these notes without turning them into accepted decisions.
