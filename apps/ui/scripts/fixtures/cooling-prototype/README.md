# Cooling prototype characterization fixtures

These JSON fixtures describe what the exploratory Cooling mock model does today
(`src/views/exploration/hardware/cooling-model.ts`). They exist so that graphical exploration
can change the prototype on purpose and notice when it does.

They are characterization tests of the prototype. They are NOT normative for the future Rust
engine. [ADR 0015](../../../../../docs/adr/0015-fans.md) is the norm; where a fixture and the ADR
disagree, the fixture is wrong or the prototype is a documented simplification.

Format: a suite holds `cases`; a case has a `setup` (temperatures, sensors, curves and controls;
omitted control fields take the defaults listed in `cooling-prototype.test.mjs`) and ordered
`checkpoints`. A checkpoint applies its `steps` (`temps`, `step` or `patch-sensor`), then compares `expect` paths
(`sensor.<id>`, `curve.<id>`, `control.<id>.target|percent`, and `users.sensor.<id>` or `users.curve.<id>` for the objects that still use one, comma separated) with a 0.05 tolerance.
