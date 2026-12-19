# CurvePreview

**Stable ID:** curve-preview
**Selection:** [Component manifest](../../../apps/ui/components.manifest.ts)
**Typed props:** [Props](../../../apps/ui/src/components/curve-preview/contract.ts)

Exploratory only. A read-only plot of one curve over 0 to 100 degrees and 0 to 100 percent, with the current operating point and
dashed guides to both axes. The caller supplies a `sample` function, so the plot and the simulation share one interpolation and the
component never computes demand itself. Optional `points` draw the curve's handles as passive dots; editing stays in the Cooling
curve editor. The component receives display data only.

Run the cooling-v2 Chrome contract and the stable bundle exclusion test. Keep the current point visually distinct from the handles,
and keep forced-colors styling.
