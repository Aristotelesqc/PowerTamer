> **Provenance.** Gemini 4 Hydrogen (High) through the Antigravity CLI, plan mode, 2026-12-05, from
> the consolidated ChatGPT (GPT-6.2) + Gemini 4 Neon audit comments on 18 issues and 11 pull
> requests, with issue bodies, ADRs and workflows at main `4b3cdfd` and the open pull request heads
> listed below. Prompt: [2026-12-05-consolidated-audit-prompt.md](2026-12-05-consolidated-audit-prompt.md)
> (task E). Raw report below, unedited except that the model's own "coordinator verification notes"
> line was removed. Caller's verification notes:
> - Every issue comment link resolves to a comment in the audit set.
> - The withdrawn findings were checked against the cited sections: ADR 0004 §3 and its two
>   existing tests, ADR 0008 §4, ADR 0009 §2, ADR 0012 Consequences, ADR 0015 §5, proposed ADR 0007
>   §§1–5 and proposed ADR 0016 §§2–3.
> - `workers.rs` (7,303 lines) and `core.rs` (2,493 lines) at `main` confirm the sizes quoted on
>   #138.

# Consolidated global audit (2026-12-05)

## Provenance

- **Reviewers:** ChatGPT (`GPT-6.2`, independent reviewer), consolidated with the owner-supplied
  Gemini 4 Neon audit and Neon's subsequent source-based corrections.
- **Date:** 2026-12-05 (audit comments posted `2026-12-06T01:02Z`–`2026-12-06T01:05Z`).
- **Revision examined:**
  - `main`: `4b3cdfd`
  - Open PR heads: `#130` (`3f311cd`), `#132` (`45539b7`), `#131` (`f8b2ed8`), `#114` (`c5a80e0`),
    `#141` (`a67f27b`), `#139` (`034bab9`), `#140` (`823ba3b`), `#142` (`d63c537`), `#134` (`9ce6dcc`),
    `#143` (`30deadf`), `#144` (`c85efda`).
- **Status:** Non-normative research and review input (`AGENTS.md`). Cite the governing ADR in
  `docs/adr/`, not this record. Neither reviewer performed a full line-by-line code audit or
  independently executed Windows or hardware tests; architectural coherence is not proof of
  implementation quality or hardware safety.

---

## Consolidated findings

### Release scope, governance, and documentation alignment

- **Preserve headless `v0.1.0` scope (ADR 0009):** `v0.1.0` covers the portable ZIP, minimal tray,
  keep-awake, DDC/CI and recovery, autostart/uninstall, and required physical/headless validation.
  Settings UI, runtime tiers, CPU tuning, and elevated/cooling modules are post-`v0.1.0` (`P1+`).
  Use GitHub milestones alongside owner-set priorities and split spanning acceptance criteria.
  ([#5](https://github.com/Aristotelesqc/PowerTamer/issues/5#issuecomment-7448847612),
  [#11](https://github.com/Aristotelesqc/PowerTamer/issues/11#issuecomment-7448890859),
  [#142](https://github.com/Aristotelesqc/PowerTamer/issues/142#issuecomment-7448848409))
- **Documentation alignment rule and ADR hygiene:** On accepting an ADR, update directly
  contradicted normative text, add dated scoped `Partially superseded by` / `Amended by` notes in
  earlier ADRs (naming sections and surviving rules without changing original dates or rationale),
  update `docs/adr/README.md`, distinguish `Extends` from `Supersedes`, keep code out of ADR PRs,
  and update `README.md` only to match actual product status. Allow `ci/` branch prefixes.
  ([#140](https://github.com/Aristotelesqc/PowerTamer/issues/140#issuecomment-7448848021),
  [#142](https://github.com/Aristotelesqc/PowerTamer/issues/142#issuecomment-7448848409))
- **Short derived cross-ADR guides:** Add concise non-normative guides (with exact ADR section
  links, never competing specs) for threat modeling (+ `SECURITY.md`), precedence/ownership +
  fixtures, and hardware/performance validation, plus a release-specific third-party license/notice
  inventory (`THIRD_PARTY_NOTICES.md`) and SBOM.
  ([#5](https://github.com/Aristotelesqc/PowerTamer/issues/5#issuecomment-7448847612),
  [#47](https://github.com/Aristotelesqc/PowerTamer/issues/47#issuecomment-7448867991),
  [#57](https://github.com/Aristotelesqc/PowerTamer/issues/57#issuecomment-7448867556),
  [#59](https://github.com/Aristotelesqc/PowerTamer/issues/59#issuecomment-7448867155),
  [#140](https://github.com/Aristotelesqc/PowerTamer/issues/140#issuecomment-7448848021))

### Physical validation, runtime safety, and testing

- **Physical evidence before further hardware speculation:** Run `#109` (connector-scoped monitor
  recovery snapshots outside any MSIX-packaged session) and `#37` Part 1 (matched headless
  `v0.1.0` baseline vs. Windows alone) first; split `#37` Part 2 (P1 300–500-trial statistical
  qualification for ADR 0004/0013) out of `v0.1.0`.
  ([#109](https://github.com/Aristotelesqc/PowerTamer/issues/109#issuecomment-7448865466),
  [#37](https://github.com/Aristotelesqc/PowerTamer/issues/37#issuecomment-7448865848))
- **Inhibitor-between-selection-and-Off edge case:** Recheck fresh authority at DDC Off dispatch
  and settle explicit precedence between lock/pre-timeout protection, ordinary OS timeout, and
  per-monitor modes without blocking already-authorized `On` recovery.
  ([#13](https://github.com/Aristotelesqc/PowerTamer/issues/13#issuecomment-7448866284),
  [#17](https://github.com/Aristotelesqc/PowerTamer/issues/17#issuecomment-7448866730))
- **Observation mode (`#135`) recovery boundary:** Block **new** policy mutations while keeping
  journal-authorized recovery/handback available; distinguish `entering/draining`, `observing`, and
  `degraded recovery` states; settle keep-awake scope explicitly.
  ([#135](https://github.com/Aristotelesqc/PowerTamer/issues/135#issuecomment-7448879756))
- **Property testing, fuzzing, and modularization:** Target pure reducers, journal/authorization
  fakes, profile resolver, and IPC framing/dispatch with reproducible seeds (`#137`); modularize
  `workers.rs` (`#138`) at a relevant monitor-worker change in a dedicated behavior-preserving PR.
  ([#137](https://github.com/Aristotelesqc/PowerTamer/issues/137#issuecomment-7448880406),
  [#138](https://github.com/Aristotelesqc/PowerTamer/issues/138#issuecomment-7448880767))

### Config, UI/UX, supply chain, and pending ADRs

- **Storage and contract alignment (`#38` / `#131`):** Keep snapshot `revision`, stored config, and
  verified Windows applied state distinct; preserve real/mock fixture parity and separate config,
  journal, and diagnostics.
  ([#38](https://github.com/Aristotelesqc/PowerTamer/issues/38#issuecomment-7448881336),
  [#131](https://github.com/Aristotelesqc/PowerTamer/issues/131#issuecomment-7448881076))
- **UI hierarchy, ownership view, and icons:** Treat `DESIGN.md` card/line/viewport limits as
  defaults with documented exceptions (complex controls, accessibility scaling, translations, safety
  notices); require preview/confirmation for hazardous/calibrated/coupled/profile writes; never hide
  degraded or unverified recovery; merge stacked `#114`/`#141` in normal order; route icon-source
  changes through an ADR rather than silently amending ADR 0001; verify live EN/FR, high contrast,
  and Narrator.
  ([#114](https://github.com/Aristotelesqc/PowerTamer/issues/114#issuecomment-7448892097),
  [#134](https://github.com/Aristotelesqc/PowerTamer/issues/134#issuecomment-7448881772),
  [#136](https://github.com/Aristotelesqc/PowerTamer/issues/136#issuecomment-7448880076),
  [#141](https://github.com/Aristotelesqc/PowerTamer/issues/141#issuecomment-7448892409),
  [#144](https://github.com/Aristotelesqc/PowerTamer/issues/144#issuecomment-7448882199))
- **CI, supply chain, and licensing:** Pin all action SHAs, verify repository branch protection and
  Dependabot alerts/updates in GitHub settings, add a required-check gate that handles path-filtered
  jobs cleanly, and review third-party licenses/SBOM without blocking headless `v0.1.0`.
  ([#57](https://github.com/Aristotelesqc/PowerTamer/issues/57#issuecomment-7448867556),
  [#139](https://github.com/Aristotelesqc/PowerTamer/issues/139#issuecomment-7448848838))
- **Pending ADRs (`#130`, `#132`) and future modules:** Resolve `#130` enrollment scope and `#132`
  machine-wide write scope / unresolved-uninstall policy; keep `#119`/`#125`/`#126` cooling safety
  gates and Fan Control crash limitations intact; keep GPU telemetry typed and energy metrics honest
  (`#25`/`#60`); defer scriptable `powertamer` CLI (`#75`) and orthogonal UPS context (`#59`) to
  future owner decisions.
  ([#25](https://github.com/Aristotelesqc/PowerTamer/issues/25#issuecomment-7448891796),
  [#60](https://github.com/Aristotelesqc/PowerTamer/issues/60#issuecomment-7448891196),
  [#75](https://github.com/Aristotelesqc/PowerTamer/issues/75#issuecomment-7448891488),
  [#119](https://github.com/Aristotelesqc/PowerTamer/issues/119#issuecomment-7448868357),
  [#130](https://github.com/Aristotelesqc/PowerTamer/issues/130#issuecomment-7448849235),
  [#132](https://github.com/Aristotelesqc/PowerTamer/issues/132#issuecomment-7448849722))

---

## Withdrawn and rejected findings (do not re-raise)

| Withdrawn / rejected claim | Why it was withdrawn & governing ADR section |
|---|---|
| Missing thermal watchdog / arbitrary 10–15 s TTL | Already specified via independent liveness/progress monitoring, positive fencing, and per-device/mode end-to-end deadlines validated against worst thermal load in **ADR 0015 §5** (`Cooling and watchdog`, `Motherboard supervised restore`, `Safe-cooling gate`, `Backend A exception`) and **proposed ADR 0007 §5**. ([#5](https://github.com/Aristotelesqc/PowerTamer/issues/5#issuecomment-7448847612), [#119](https://github.com/Aristotelesqc/PowerTamer/issues/119#issuecomment-7448868357), [#130](https://github.com/Aristotelesqc/PowerTamer/issues/130#issuecomment-7448849235)) |
| Absent confused-deputy / same-user boundary protections in helper | Already specified via protected Program Files deployment, protected staging + pinned Minisign verification, closed typed commands, live target/range/authority rechecks, untrusted same-user treatment, defense-in-depth peer checks, and fixed `powertamer.exe` roles in **proposed ADR 0007 §§1–4**. ([#5](https://github.com/Aristotelesqc/PowerTamer/issues/5#issuecomment-7448847612), [#47](https://github.com/Aristotelesqc/PowerTamer/issues/47#issuecomment-7448867991), [#130](https://github.com/Aristotelesqc/PowerTamer/issues/130#issuecomment-7448849235)) |
| Missing interactive resume / stabilization logic | Already specified in **ADR 0004 §3** (`Suspend and resume`: immediate pre-sleep `Drowsy` release, `resume_stabilize_sec`, interactive cancellation; unit tests already exist). ([#5](https://github.com/Aristotelesqc/PowerTamer/issues/5#issuecomment-7448847612), [#13](https://github.com/Aristotelesqc/PowerTamer/issues/13#issuecomment-7448866284)) |
| Missing elevated / protected process-target rules | Already covered in **ADR 0008 §4** (`Application, coverage and privilege`: unelevated core restricted to same-user non-elevated targets; elevated/foreign targets deferred to opt-in ADR 0007; protected targets unsupported). ([#5](https://github.com/Aristotelesqc/PowerTamer/issues/5#issuecomment-7448847612)) |
| Profile `A -> B` loses original OS restore value | Already prevented by **proposed ADR 0016 §2** (original pre-claim state vs. pre-step state vs. last verified owned state), **§3** (semantic diff/compensation), **ADR 0014 §§2–4**, and **ADR 0005 §2**. ([#59](https://github.com/Aristotelesqc/PowerTamer/issues/59#issuecomment-7448867155), [#132](https://github.com/Aristotelesqc/PowerTamer/issues/132#issuecomment-7448849722)) |
| `#141` and `#114` are competing UI shells (close one) | `#141` targets `feat/ui-pages-1` (`#114`); they are stacked per `AGENTS.md`, not competing. ([#5](https://github.com/Aristotelesqc/PowerTamer/issues/5#issuecomment-7448847612), [#114](https://github.com/Aristotelesqc/PowerTamer/issues/114#issuecomment-7448892097), [#141](https://github.com/Aristotelesqc/PowerTamer/issues/141#issuecomment-7448892409)) |
| `.NET NativeAOT` reverses the UI stack decision | NativeAOT (`#125`, **ADR 0015 §4**) is an optional motherboard hardware adapter with `.NET SDK` at build time only; `powertamer-ui` remains Tauri 2 / Svelte 5 (**ADR 0001**). ([#5](https://github.com/Aristotelesqc/PowerTamer/issues/5#issuecomment-7448847612), [#119](https://github.com/Aristotelesqc/PowerTamer/issues/119#issuecomment-7448868357)) |
| ADR 0012 accepted before `#109` hardware test is a process error | Intentional owner decision recorded in **ADR 0012 `Consequences`**; `#109` gates production confirmation. ([#5](https://github.com/Aristotelesqc/PowerTamer/issues/5#issuecomment-7448847612), [#109](https://github.com/Aristotelesqc/PowerTamer/issues/109#issuecomment-7448865466)) |
| Missing Windows Authenticode signing in `0.x` | Explicit deferral in **ADR 0009 §2** (`No Authenticode certificate during 0.x`) and `docs/releasing.md`; trust-on-first-use limitation documented in **proposed ADR 0007 §2 & Owner decisions** (revisit before public privileged/driver distribution). ([#5](https://github.com/Aristotelesqc/PowerTamer/issues/5#issuecomment-7448847612), [#57](https://github.com/Aristotelesqc/PowerTamer/issues/57#issuecomment-7448867556), [#130](https://github.com/Aristotelesqc/PowerTamer/issues/130#issuecomment-7448849235)) |
| Retroactively changing ADR dates / bypassing ADR-first / elevating `#78` to P0 | Rejected: keep original ADR dates, follow ADR-first PR separation (`AGENTS.md`), and keep `#78` at `priority:p1` outside headless `v0.1.0`. ([#5](https://github.com/Aristotelesqc/PowerTamer/issues/5#issuecomment-7448847612), [#140](https://github.com/Aristotelesqc/PowerTamer/issues/140#issuecomment-7448848021), [#142](https://github.com/Aristotelesqc/PowerTamer/issues/142#issuecomment-7448848409)) |
| Standalone support-bundle issue / separate CLI binary / non-Windows font parity | Support bundle belongs in `#60`; future CLI subcommands belong in `powertamer.exe` (`#75`); non-Windows browsers need not render `Segoe Fluent Icons`. ([#60](https://github.com/Aristotelesqc/PowerTamer/issues/60#issuecomment-7448891196), [#75](https://github.com/Aristotelesqc/PowerTamer/issues/75#issuecomment-7448891488), [#144](https://github.com/Aristotelesqc/PowerTamer/issues/144#issuecomment-7448882199)) |
