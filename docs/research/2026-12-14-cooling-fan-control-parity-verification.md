> **Provenance.** Independent verification by Claude Opus 5.5 (Claude Code subagent), 2026-12-15, of
> [the cooling research report](2026-12-14-cooling-fan-control-parity.md) as found in the working tree
> of the `docs/cooling-research` branch (HEAD `8059602`; the report file was untracked, blob
> `0ed4b15`), against `dev` at `8059602`. PR heads checked: #276 at `c534197`, #285 at `7bd8dad`.
> Scripts run: Appendix A and Appendix B copied verbatim to a scratch directory outside the
> repository and run with `python -I` (CPython 3.13); an independent check script recomputed
> fixtures A, B, F, G and H, and ports of the #276 and #285 interpolators. Sources reachable:
> GitHub API (`gh`) for PowerTamer, Rem0o/FanControl.Releases (issues, discussions, releases,
> `version.json`), LibreHardwareMonitor, dotnet/runtime, namazso/PawnIO and PawnIO.Modules;
> NVIDIA/go-nvml `nvml.h` (pinned commit and `main`); NVIDIA/nvapi `nvapi.h`; NVML change logs
> (latest, 615, R535 archive); NuGet flat container (BlackSharp.Driver 1.0.0); crates.io; Crossref;
> Microsoft Learn; mozilla.org MPL-2.0; getfancontrol.com docs; SciPy docs. Unreachable or not
> attempted: the R520 NVML archive change log (HTTP 404), FACEIT help pages, the NVIDIA developer
> forum and the Tweakers/laodev/Reddit secondary sources.

# Verification of the cooling and Fan Control parity research (revision 2.1)

## Summary

Most decision-relevant first.

- **The scripts reproduce what they compute.** Appendix A passes all its assertions and Appendix B
  prints every value of the S1–S4b × W1–W6 table exactly. My own recomputation of A1–A12, B1–B7,
  F, G1–G2 and H1–H8 matches the tables. But Appendix A covers less than claimed: it asserts only
  A1–A12 (mostly the historical value), three PCHIP values of F and the H1–H8 outputs. B, C, D,
  G, the natural-spline numbers, the 12-tick H trace and H_EXT are not in any script. D1 gives no
  input trace, and the H trace gives no parameters, so neither can be reproduced.
- **The A2 avoid-region solver conflicts with ADR 0015 §2 step 4, and the report does not say
  so.** Its "atomic" jumps move 14 points in H1 and 33 points (33% → 66%) in H8 from the last
  acknowledged demand. Downward drops work the same way (a probe went 55% → 47% in one tick). ADR
  0015 lets only "a start, authorized stop and safety action" bypass the step limit. The report
  even places Avoid after Step in its pipeline (§9.1). Adopting A2 therefore needs an explicit ADR
  exception for avoid transitions, or a solver that respects step limits.
- **The "S2 vs S4b" conclusion does not follow from the simulation.** S4b was introduced to reject
  noise. It beats S4 only in W6 (9 vs 34 reversals) and is worse than S4 on reversals and travel in
  W1 (19 vs 3, 95.1% vs 90.3%) and W3 (15 vs 9, 249.4% vs 210.5%). S2 has fewer W6 reversals (3)
  than S4b. S4b also differs from S4 in three ways: hysteresis, baseline point (50% vs 55% at
  70 °C) and trim gains and limits. One seed and one parameter set per controller cannot carry a
  ranking. What the data support is the report's other conclusion: discard S1 and keep Auto a
  deferred spike (A5b).
- **The ADR 0015 §5 text is a faithful paraphrase but not verbatim.** It merges §3 material (the
  `-c` switch, no service mode or IPC) and renumbers the rules. The substance matches
  `docs/adr/0015-fans.md:340-352` at `8059602`. The ADR rules the report attributes on curves,
  hysteresis at limits, Trigger initialization, ZOH time average, the RPM command path, manual
  override, zero speed and stall all match §2.
- **Two "new" findings are already in ADR 0015.** The "fresh-process LHM recovery trap" (§7.1
  item 5, called a "new discovery" in §1.2 item 9) and bidirectional core/writer supervision are
  both stated in ADR 0015 §5 (`0015-fans.md:302-321`). Neither needs an amendment.
- **NVML introduction versions are partly wrong.** Per NVIDIA's change log, `SetFanSpeed_v2`,
  `SetDefaultFanSpeed_v2` and `GetMinMaxFanSpeed` were added in v515 (not R520), and
  `GetTargetFanSpeed`, `GetFanControlPolicy_v2` and `SetFanControlPolicy` in v520 (not R535). The
  >100% change to `GetFanSpeed`/`_v2` came in v450 (not R535). Confirmed: the "intended speed"
  wording on `GetFanSpeed_v2` and `GetFanSpeedRPM`, `GetFanSpeedRPM` in v565,
  `NVML_TEMPERATURE_GPU_MAX` in v615, and `nvmlDeviceGetTemperature` deprecated (`DEPRECATED(13.0)`)
  in favor of `nvmlDeviceGetTemperatureV`. The same header contradicts itself: the
  `GetTargetFanSpeed` comment calls `GetFanSpeed_v2` "the actual current speed". That supports
  treating NVML speed as untrusted for stall detection.
- **LHM's default kernel driver is HAWK, not PawnIO.** On LibreHardwareMonitor `master`
  (`920c782`), `HardwareDriver._kind` has no initializer and `HardwareDriverKind` lists `Hawk`
  first, so the default is HAWK. #125 must set `PawnIo` explicitly. This settles an open question
  of the report. BlackSharp.Driver 1.0.0 is MPL-2.0. Its assembly references `HAWK.sys.gz`; I did
  not establish whether that payload is embedded.
- **Two cited sources are wrong, and two "unavailable" sources are available.**
  `dotnet/runtime#138396` concerns System.Speech, CodeDom and MEF `IsAotCompatible` metadata, not
  System.Management. `#117785` concerns cDAC/SOS; it mentions NativeAOT non-unloadability only in
  passing. Reference [68] points to the wrong repository. `FanControl.Releases#3071` and
  LibreHardwareMonitor PR #2529 can both be read through the GitHub API.
- **PR audit: mostly confirmed, with two attribution errors.** The PR #285 TimeAvg count array,
  `syncControlsToTargets` overwrite, cycle checks and `top-n`, the PR #276 `timeFirst`/Top-N, the
  `removeRule` guard, the 4-fan/2-curve caps and the 0.1 rounding all hold. "Manual offset
  application" is true of #276 only: #285 skips the offset in manual mode. The claim that monotone
  cubic is "safe only when strictly Fritsch-Butland/Moler PCHIP" is too strong: the #276
  (harmonic-mean) and #285 (Fritsch-Carlson with circle limiter) variants also showed no overshoot
  on both test curves. The report misses that #285's Mix curve drops null children, a silent
  null-skip in a control path.
- **The B3–B5 matrix must be read as rows = sensors, and the text does not make that explicit.**
  "3 sensors x 3 frames" implies it, but B1 lists frame tuples (frame-major). Read as rows =
  frames, B4 gives 50/50 and the counterexample disappears; B3 and B5 hold either way.

## Verification table

Repository paths are at `8059602` unless another commit is named. "Script" means my own run in the
scratch directory.

### Numbers

| Claim | Section | Verdict | Evidence |
|---|---|---|---|
| A1–A12 `historical_integral`, `current_state`, `control_admissible`, `derived_exp` | 4.1 | Confirmed | Script: all 15 rows match (e.g. A1 53.0, A1b 48.0, A5 46.0 fresh exp 26, A6/A7 46.0 not admissible, A11b 55.0 exp 26, A12 `buffer_overflow`). A1b count mean 60 vs ZOH 48 holds if the t=8 sample counts. A12 evicts both t=8 and t=13, not only t=8. |
| "Every numerical fixture" (A, B, C, D, F, G, H) reproduced by Appendix A | 4, A, 9.5 | Refuted | Appendix A asserts A1–A12, F at 45.5/48/70 and H1–H8 outputs only; no B, C, D, G, natural-spline, H-trace or H_EXT code. |
| B1, B2, B6, B7 values | 4.2 | Confirmed | Script: B1 50/80, B2 85/76, B6 22.5/22.5 and 30/25, B7 35/50. B1 is a 3-frame variant; the #276 test itself uses 2 frames (cpu/gpu) and gets 80/50 (#276 `apps/ui/scripts/exploration.test.mjs`). |
| B3–B5 with `T` | 4.2 | Confirmed only with rows = sensors | Script: rows = sensors gives B4 20/50 and B5 50/80; rows = frames gives B4 50/50 (no counterexample), B5 50/80. Not stated explicitly; B1 uses frame-major tuples. |
| Algebraic matrix inequalities | 4.2 | Confirmed (minor issues) | All listed inequalities are valid (minimax, Jensen for convex Top-N mean). "5 identities" counts 6 COMMUTES entries; "TopN-Mean not idempotent" is wrong (Top-N mean of equal values is that value). |
| C1–C3 | 4.4 | Confirmed by hand | C1: 50→40%, 56→52% at t=6; C2: 78→96%, accept 100% at t=3; C3: 46→32% at t=6. Not in any script. |
| D1–D3 | 4.4 | D2, D3 confirmed by hand; D1 unverified | Thresholds shift to 67/42; D2 init High at 50 °C matches ADR 0015 §2 Trigger row. D1 gives no input trace. |
| F: PCHIP 18.53/36.10/71.65; natural spline 96.47 at 50 °C, 39.85 at 70 °C; non-monotonic curve 60.29/49.93 | 4.5 | Confirmed, one correction | Script reproduces all values; PCHIP monotone on the staircase. The natural spline's peak on [46, 60] is 102.61%, not 96.47% (96.47 is the value at 50 °C). |
| G1, G2 | 4.7 | Confirmed | Script: 48.889%, 1202.5 RPM, 1154.4 RPM, 48.444%. |
| Quantization error "±2.5 to ±25 RPM" at q = 1% | 4.7 | Corrected | With this table the maximum half-step error is 11.25 RPM (22.5 RPM/% × 0.5); up to 22.5 with ceiling quantization. |
| H1–H8 outputs and tags | 4.8 | Confirmed | Script reproduces outputs; tags carry no parameters in code. |
| Plant equilibria 66.37% at 180 W/75 °C, 82.78 °C at 260 W/100% | 4.6 | Confirmed | Closed form: G = 3.6 W/K gives u = (2.5/3.4)^(4/3) = 0.6637; G = 4.5 W/K gives 25 + 260/4.5 = 82.78 °C. |
| S1–S4b × W1–W6 table | 4.6 | Confirmed | Appendix B output identical to every cell. W1 "constant" is 180 W only for t ∈ [10, 180). |

### Internal consistency

| Claim | Section | Verdict | Evidence |
|---|---|---|---|
| S4b "rejects sensor noise"; S2 vs S4b is the trade-off to carry forward | 4.6 | Refuted as a conclusion | W1 reversals 19 vs 3 (S4), W3 15 vs 9; W6 9 vs 34 (S4) but 3 for S2. S4b changes baseline (50 vs 55 at 70 °C) and gains (0.45/0.12/−20 vs 0.40/0.10/−15) besides hysteresis (Appendix B `S4_CurvePlusTrim`). Single seed, no sensitivity study. "Discard S1" and "defer Auto" are supported. |
| AvoidRegion jump (H8 33 → 66) and ADR step limits | 4.8, 9.1 | Contradiction not disclosed | ADR 0015 `0015-fans.md:135-142`: only start, authorized stop and safety action bypass the step limit. Report only says "jump atomically" and orders "Step -> Feasible-Set Avoid". Jumps from `last_ack`: H1 +14, H7 +15, H8 +33; downward probe 55 → 47. |
| Trigger projection to Backend A | 6.2, 6.3 T5 | Inconsistent | Row says exact only with `H_up == H_dn == 0`, then says bake `H_up`/`H_dn` into thresholds. Baking is wrong when `ignore_limits` is on, because ADR 0015 then uses the unshifted limit (`0015-fans.md:105-107`). |
| `Sum` on `TemperatureC` should be disallowed | 4.3 | Conflicts with ADR | ADR 0015 Mix sensor allows sum for inputs of the same quantity and unit (`0015-fans.md:81`). Rejecting it needs an ADR change; a warning does not. |
| Fresh-process LHM restore is a "new discovery" | 1.2 #9, 7.1 #5 | Refuted (novelty) | Already in ADR 0015 §5 (`0015-fans.md:310-321`). |
| A6 makes NVML control qualifiable with an in-process thermal watchdog | 7.2 | Incomplete | The safe-cooling gate still requires a qualified mechanism when the writer dies (`0015-fans.md:322-339`); A6 does not address what NVML manual policy does after helper death. |
| Python oracle as "exact 1:1" source for Rust ports | 9.5 | Port hazard | `solve_avoid_quantized` uses Python `round()` (half to even); Rust `f64::round` rounds half away from zero. Ties such as 48.5 differ. |

### PowerTamer ADRs, issues and PRs

| Claim | Section | Verdict | Evidence |
|---|---|---|---|
| "Verbatim" ADR 0015 §5 Backend A exception, 2026-12-05 | 6.1 | Corrected | Faithful paraphrase, not verbatim; adds §3 rules (`0015-fans.md:168-178`) to §5 text (`0015-fans.md:340-352`). Date matches the owner decision (`0015-fans.md:503-508`). |
| Graph/Linear/Mix/Trigger/Flat/Sync rules; Trigger init "low at or below lower, else high" | 3, 4.4 | Confirmed | `0015-fans.md:87-94`. |
| Hysteresis anchor, strictly rising/falling, timer cleared on region exit or invalid input; ignore at limits keeps the response timer | 4.4 | Confirmed | `0015-fans.md:96-108`. |
| Time average: ZOH, fresh gap-free full window, failed sample is a gap, overflow is incomplete, reset on invalidation | 4.1 | Confirmed | `0015-fans.md:82`; "readings at or past expiry are unusable" at `:75`; derived expiry is the earliest input's at `:77`. |
| RPM mode needs a verified RPM command path; table estimate cannot stand in; reject out-of-domain; quantize without crossing a safety bound | 4.7 | Confirmed | `0015-fans.md:143-151`. A1 is a true amendment; G2's ceiling rule restates existing ADR text. |
| Manual override bypasses curve, offset and filters but needs the bound curve's inputs valid | 4.4, 8.2 | Confirmed | `0015-fans.md:119-124`. A5a would change this and is a true amendment. |
| Zero speed opt-in inside a verified envelope; envelope exit forces start; stall → safe cooling | 8.2 | Confirmed | `0015-fans.md:125-134`. |
| ADR numbers and titles (0001, 0006, 0007, 0013, 0014, 0015, 0016, 0018, 0022, 0023, 0026, 0028) | 1.1, 2.1 | Confirmed | `docs/adr/README.md:13-41`; thin client at `0006-contracts-protocol-mock.md:18`; Task Scheduler roles at `0007-elevated-helper.md:34-43`; 1 Hz telemetry at `0013-collection-layer.md:56`; uPlot at `0001-ui-stack.md:34`. |
| "Conformance mocks run ... the real #121 pure engine" | 2.1 | Unverified | Not stated in ADR 0006, 0018, 0022 or 0028; ADR 0015 only asks for shared real/mock fixtures. A design proposal, not an ADR fact. |
| ADR 0013 / #239 | 2.1 | Corrected (minor) | ADR 0013's issue is #112 (closed); #239 implements it (open, P1). |
| Issue titles and priorities #119–#127, #239, #59, #32, #109, #202 | 2, 10 | Confirmed | `gh issue view`: #119 and #121–#127 P2 (#127 `status:review`), #239 P1, #59 P1, #32 P1, #109 P0, #202 P1; #120 closed. |
| #47 and #78 as open infrastructure gates to "complete" | 10.1 | Corrected | Both are closed ADR issues (ADR 0007, ADR 0016). Their implementation is tracked elsewhere. |
| PR #285 `TimeAvgCustomSensor.history: number[]`, count-based mean | 5 | Confirmed | #285 `cooling-model.ts:24-32, 464-471, 633-644`. |
| PR #276 count-based window and partial-history means | 5 | Confirmed (different form) | #276 `fan-model.ts:70-92`: a 1-frame-per-second slice of `rule.seconds` frames; early series entries use fewer frames. No `TimeAvgCustomSensor` type in #276. |
| `timeFirst` and Top-N (#276); `top-n` (#285) | 5 | Confirmed | #276 `fan-model.ts:21, 75-80`; #285 `cooling-model.ts:5, 453-457`. |
| Cycle checks `wouldCreateSensorCycle`/`wouldCreateCurveCycle` (#285); positional slots and 4-fan/2-curve caps (#276) | 5 | Confirmed | #285 `cooling-model.ts:376-416`; #276 `fan-model.ts:4, 84-86, 124, 129-136`. |
| `removeRule` dependency guard | 5 | Confirmed | #276 `fan-model.ts:150-161`. |
| `syncControlsToTargets` overwrites without step limiting | 5 | Confirmed | #285 `cooling-model.ts:564-594`, called on edits (`CoolingSpace.svelte:156, 281, 443`). |
| 0.1 rounding | 5 | Confirmed | #276 `fan-model.ts:81`; #285 throughout (e.g. `:458, 505, 592`). |
| Manual offset application in #276 and #285 | 5 | Corrected | Only #276 adds the offset to manual demand (`fan-model.ts:105-106`); #285 does not (`cooling-model.ts:548-554`). |
| Monotone cubic is safe only as Fritsch-Butland/Moler PCHIP | 5 | Corrected | #276 (`interpolate.ts`, harmonic-mean tangents, zero end slopes) and #285 (`cooling-model.ts:283-332`, Fritsch-Carlson with circle limiter) show no overshoot on both test curves in the script. Their values differ (F at 70 °C: 79.55, 70.08, 71.65), so the engine must pin one variant with fixtures. |
| Not reported: #285 Mix curve skips null children | 5 | Omission | #285 `cooling-model.ts:510-513` filters `percent !== null`; ADR 0015 requires all referenced inputs (`0015-fans.md:85`). |

### External facts

| Claim | Section | Verdict | Evidence |
|---|---|---|---|
| `GetFanSpeed_v2` and `GetFanSpeedRPM` documented as "intended" speed; blocked fan may differ | 7.2 | Confirmed | go-nvml `pkg/nvml/nvml.h` (`main` and `24abee7`), comments above both declarations. The same header's `GetTargetFanSpeed` comment calls `GetFanSpeed_v2` "the actual current speed". |
| `GetFanSpeedRPM` added v565 | 7.2 | Confirmed | NVML change log (latest), "Changes between v560 and v565". |
| `GetTargetFanSpeed`, `GetFanControlPolicy_v2`, `SetFanControlPolicy` added R535 | 7.2 | Corrected: v520 | Change log, "Changes between v515 and v520" (latest, 615 and R535 archive agree). |
| `SetFanSpeed_v2`, `SetDefaultFanSpeed_v2` added R520; `GetMinMaxFanSpeed` R520 | 7.2 | Corrected: v515 | Change log, "Changes between v510 and v515". |
| `GetFanSpeed`/`_v2` "updated R535 for >100%" | 7.2 | Corrected: v450 | Change log, "Changes between v445 and v450". |
| `NVML_TEMPERATURE_GPU_MAX = 1` added v615, "hottest part of the GPU die" | 7.2 | Confirmed | Change log "Changes between NVML v610 and v615"; `nvml.h` enum. Absent from the report's pinned go-nvml commit `24abee7`. |
| `nvmlDeviceGetTemperature` deprecated for `nvmlDeviceGetTemperatureV` | 7.2 | Confirmed | `nvml.h`: `DEPRECATED(13.0)`, `@deprecated Use nvmlDeviceGetTemperatureV`. Version that introduced `GetTemperatureV` not established. |
| `SetFanControlPolicy` needs privilege | 7.2 | Confirmed | `nvml.h`: "Requires privileged user." |
| `SetFanSpeed_v2`/`SetDefaultFanSpeed_v2` need admin; "limited support for non-data-center GeForce" | 7.2 | Unverified | `nvml.h` states no privilege for either and lists no `NO_PERMISSION`; quote not found. ADR 0015 already routes set/reset through the helper, so no decision changes. |
| `nvml.dll` under `NVSMI` | 7.2 | Unverified | Not checked; resolve at runtime rather than rely on the path. |
| `NvAPI_GPU_GetTachReading` limited to one fan | 7.2 | Confirmed (API shape); card reports unverified | NVIDIA/nvapi `nvapi.h`: one value per physical GPU, `NVAPI_NOT_SUPPORTED` documented. Per-card failures rest on forum reports. |
| V238 PawnIO replaces WinRing0 | 3, 7.3 | Confirmed | Release V238 (2025-09-18). The Defender "Vigorf.A on 2025-09-04" detail rests on community reports only. |
| V259, V267, V268, V282–V289 items | 3 | Confirmed | Release notes via `gh api repos/Rem0o/FanControl.Releases/releases`; `version.json` last changed in `ad6a689` (V289, 2026-12-12). V259 says "Support for PawnIO 2.1.0 driver (should fix FaceIT issue)"; "signature" is the report's gloss. |
| #2333: RPM mode is an open-loop table lookup, no PID | 4.7 | Confirmed | Discussion #2333, author replies ("not a PID type control", "no feedback loop at all", about ±50 rpm). |
| #2390 silent crash, fans at low speed until 95+ °C | 8.1 | Confirmed | Issue #2390 (open), body and a user comment saying it persists in V270. |
| #1465/#1751 warm reboot leaves fans at 100% | 8.1 | Confirmed | Issues #1465, #1751; Gigabyte Z690 boards named in comments. |
| #2590: Force Apply re-writes every tick | 3, 8.2 | Unverified | The author describes FC as "set and forget" and Force Apply as doing "basically what changing the offset does"; nothing about per-tick rewriting. |
| #3056: concurrent BIOS curves cause "register corruption races" | 8.1, 8.2 | Corrected | #3056 reports a 40% value after disabling a control; the author says BIOS curves and FC running together "will result in a conflict". No corruption claim. |
| #944/#2425 Auto curve has hidden state and suits constant load | 3, 4.6 | Confirmed | #944 author: built-in "state/memory", "knows what's best"; #2425 author: "works best on constant load scenarios". |
| #2675 Trigger has a single response time | 3 | Confirmed | Discussion #2675, author: "no individual response time for up and down". |
| FC docs: ignore hysteresis at limits also ignores response time; Auto step halved and response time doubled when cooling; proportional offset; `.sensor` first line | 3, 4 | Confirmed | getfancontrol.com/docs. |
| LHM PR #2666 merged; `HardwareDriverKind.Hawk`/`PawnIo` | 7.1 | Confirmed | PR #2666 merged 2026-12-09; `LibreHardwareMonitorLib/KernelDriver/HardwareDriverKind.cs`. |
| Default driver kind unknown | 7.1, 10.2 | Settled: HAWK | `HardwareDriver.cs` at `920c782`: `private static HardwareDriverKind _kind;` (default `Hawk`); `CreateDriver` falls back to `Hawk`. |
| LHM deps (System.Management 11.0.0, HidSharp 2.6.4, BlackSharp.*) and MPL-2.0 | 7.1, 7.5 | Confirmed | `LibreHardwareMonitorLib.csproj` on `master`; repository licence MPL-2.0. |
| BlackSharp.Driver licence unverified | 7.5 | Settled: MPL-2.0 | NuGet `blacksharp.driver.1.0.0.nuspec`: `<license type="expression">MPL-2.0`. The assembly's metadata names `HAWK.sys.gz`; no embedded payload was confirmed. |
| `dotnet/runtime#61960`: System.Management built-in COM fails under trimming/NativeAOT | 7.1 | Confirmed | Issue #61960 (open), member comment. |
| `dotnet/runtime#138396` supports the System.Management risk | 7.1 | Refuted | #138396 is about System.Speech, System.CodeDom and MEF packages declaring `IsAotCompatible`. |
| NativeAOT DLL cannot be unloaded (`#79348`, `#117785`) | 7.1 | Confirmed (#79348); #117785 weak | #79348 member: "Unfortunately no." #117785 is a cDAC/SOS issue that only cites dotnet/runtime#103028. |
| NULL DACL lets any user add rules (denial of service) | 7.4 | Confirmed | Microsoft Learn, MutexSecurity Remarks. |
| Synchronize to wait, Modify to release | 7.4 | Confirmed | Microsoft Learn, Mutex.OpenExisting Remarks. `0x00120001` = READ_CONTROL | SYNCHRONIZE | 0x0001; MUTEX_MODIFY_STATE and MUTANT_QUERY_STATE share 0x0001. |
| PawnIO.Modules LGPL-2.1-or-later; PawnIO GPL-2.0-or-later with exception | 7.5 | Confirmed | Repository licence metadata, `LpcIO.p` header ("or (at your option) any later version"), PawnIO README. |
| MPL-2.0 Secondary Licenses include AGPL-3.0 (§1.12, §3.3) | 7.5 | Confirmed | mozilla.org/MPL/2.0. |
| `nvml-wrapper` 0.13.0 MIT/Apache-2.0 | 7.2, 7.5 | Confirmed | crates.io API. |
| PCHIP attribution | 4.5 | Confirmed, one correction | Crossref: Fritsch & Carlson, SIAM J. Numer. Anal. 17(2):238–246 (1980); Fritsch & Butland, 5(2):300–304 (1984) in *SIAM J. Sci. Stat. Comput.* (report and SciPy write "SIAM J. Sci. Comput."); Moler 2004. SciPy 1.18.0 cites Fritsch-Butland for the weighted harmonic mean (same weights as the report) and Moler for the one-sided end slopes. |
| FC #3071 and LHM #2529 unretrievable | 10.2, 11 | Refuted | #3071 "Crashes cause the manual fan values to become permanent"; LHM PR #2529 "W836XX - Allocate `_restoreDefaultFanPwmControlRequired`" (merged 2026-09-17). Reference [68] points to `shm11C3/HardwareVisualizer#2529`. |

## Implications for #121

**Take from the report**

- ZOH time average with half-open coverage and freshness at closed `t_now`, kept separate:
  control admissible only if both hold. Port fixtures A1–A12 as virtual-clock tests. They match
  ADR 0015 §2 and pass, but add assertions for `current_state` and `derived_exp` on every row.
- Ingest rules: reject stale generations and out-of-order samples, break same-timestamp ties by
  `seq`, reset on generation change, treat overflow as invalid. ADR 0015 already requires all of
  these.
- Stable IDs with DFS/Kahn cycle rejection (from #285), the dependency deletion guard (from #276)
  and typed validation errors.
- Spatial-before-temporal ordering as an explicit, typed choice, with B1, B2 and B4–B7 as tests.
  Write B3–B5 with explicit sensor and frame axes.
- Hysteresis and Trigger fixtures C1–C3 and D2–D3. Rewrite D1 with its input trace.
- Floor-preserving quantization (G2). This is already ADR 0015 §2 step 5.
- Keep `f64` until adapter quantization. Drop the prototypes' 0.1 rounding, count-based averages,
  partial-history means, null-skipping Mix curve and immediate overwrite.

**Do not take**

- The Auto controllers (S1–S4b) or any "S2 vs S4b" ranking. Auto is not in ADR 0015.
- The A2 solver as written: it breaks the step-limit rule.
- `CalibratedRpmEstimate` (A1), manual-override relaxation (A5a), PCHIP (A4) or `Sum` restrictions
  on `TemperatureC`. Each changes an ADR 0015 rule.
- The Python oracle as a bit-exact reference where it rounds (`round()` is half to even).

**Needs an ADR decision first**

- **A1** `CalibratedRpmEstimate`: contradicts §2 step 5.
- **A2** avoid regions: new behavior, and it needs an explicit step-limit exception (or
  step-respecting transitions) and a downward rule.
- **A4** PCHIP: §2 Graph says "Interpolate linearly". If adopted, pin one tangent scheme and its
  fixtures, because #276, #285 and SciPy-style PCHIP give different curves.
- **A5a** manual-override input validity: changes §2 step 2.
- **A6** NVML `TachometerTrust`: affects "required fan feedback" and stall handling (§2 steps 1
  and 3). It must also answer the §5 safe-cooling gate for helper death.
- Restricting `Sum` on absolute temperature: narrows the §2 Mix sensor row.
- Offset, File and new derived-sensor kinds (Top-N, temporal map) need no ADR. ADR 0015 §2
  "Other derived sensors" lets them be registered as versioned typed kinds with rules and
  fixtures. Exposing a historical value next to an `ExpiredAtNow` state in the UI should be
  checked against ADR 0013 and ADR 0006 telemetry contracts, not assumed.

## Open checks

- Whether BlackSharp.Driver 1.0.0 (or another BlackSharp package) embeds and extracts a HAWK
  kernel driver at runtime. The assembly names `HAWK.sys.gz`; the only gzip stream found is an ELF
  image.
- When `nvmlDeviceGetTemperatureV` was introduced, and whether `SetFanSpeed_v2` and
  `SetDefaultFanSpeed_v2` return `NO_PERMISSION` unelevated on Windows GeForce drivers.
- What NVML manual fan policy does after the setting process dies (needed for A6 and the §5
  gate). This needs hardware testing.
- Fan Control's behavior for `ManualControl: true` with respect to `SelectedFanCurve`, and the
  V289 JSON field names in the §6.3 example. The report marks them `[HYP]`; they need a black-box
  probe under #122.
- D1 and the 12-tick H trace and H_EXT, once inputs and parameters are written down.
- FACEIT's current PawnIO status and the anecdotal NVAPI per-card failures; not checked.
- The report links a prompt file (`2026-12-14-cooling-fan-control-parity-prompt.md`) that is not
  in the branch.
