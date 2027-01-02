# pt-build

Builds PowerTamer from a commit already merged into `dev` or `main`, without a signing key. It is the
first slice of the Build Manager of
[ADR 0029 §2](../../docs/adr/0029-pr-mock-preview-launcher.md) (#297), and what
`install.ps1 -FromSource` will call (#300,
[ADR 0044](../../docs/adr/0044-source-install-through-core.md)). It installs nothing, starts and
stops nothing, never asks for administrator rights and is not shipped with PowerTamer.

## Use

Run it from a clean checkout of a merged commit, with its full history. The tool itself must come
from merged code: it refuses to work when it was built from a checkout with edits, or from a commit
that is not in `dev` or `main`.

```powershell
cargo run --locked --release -p pt-build -- prepare --newest dev
cargo run --locked --release -p pt-build -- prepare --commit checkout
cargo run --locked --release -p pt-build -- prepare --commit <full SHA> [--installed <full SHA>]
```

`prepare` reads `dev` and `main` from GitHub, copies the files of the commit into a sealed folder
without running any of them, and prints a JSON object with three approved values: the commit, the
SHA-256 digest of the copy, and the digest of the recipe. The recipe is printed too: the commit's
date and count, this tool's own commit, the build tools with their versions, the lock files, and the
Cargo and npm settings outside the copy. **This is what a person approves.** An agent may show it
and pass the answer on, never answer itself (ADR 0044 §2).

`prepare` also reports informational fields that are **not** part of either digest: `commit_info`
(`title` and UTC ISO-8601 `date`), `dev_commit`, `tool_behind_dev` (whether this `pt-build` commit
is strictly behind `dev`), and, when `--installed <full SHA>` is passed, `relation_to_installed`
(`same`, `newer`, `older`, `diverged`, or `unknown`). Equivalent summary lines are printed on
standard error.

```powershell
cargo run --locked --release -p pt-build -- compile --commit <full SHA> `
  --source-digest <digest> --recipe-digest <digest>
```

`compile` takes the approved values back. It refuses if the copy, a tool, a setting or `pt-build`
itself changed since. Then it builds, checks that the core and `pwrtmr` carry the approved commit, and
prints the folder of the package: `powertamer.exe`, `powertamer-ui.exe`, `cli\pwrtmr.exe` and
`manifest.json` with the size and SHA-256 of each file. The hashes prove that the files are intact, not who made them.

The manifest also repeats `crates/powertamer/compatibility.json` of the commit. `schema_ceilings` gives
the highest versions of the files in `config\` and `journal\` that the build reads. `source_install`
says which version of the install through the running core (ADR 0044) the build supports, or 0 for none
yet (#300). `prepare` refuses a commit without this file.

It needs Git, Rust (through rustup), Node.js, pnpm, the Visual Studio C++ tools and the Windows SDK. It
says which one is missing and installs none of them. A tool runs with a short list of inherited
variables, so `RUSTFLAGS`, `NODE_OPTIONS` or caller `CARGO_*` variables never reach the build, except
a validated absolute `CARGO_HOME` (an empty `CARGO_HOME` is omitted and a relative `CARGO_HOME` is
refused). Settings files of the account still apply, and any change to them asks for a new approval. A
Cargo settings file that includes other files is refused.

If a build fails, for example without a network, run `prepare` again. It gives the same digests while
nothing changed, so the approval still holds.

## Exit codes

- `0`: success.
- `1`: refusal or ordinary failure.
- `2`: invalid command-line usage.
- `4`: `AppData` virtualization probe failed or detected redirection (refuses before creating cache
  directories or locks; ADR 0047 §5).
- `5`: Windows blocked a program needed by `pt-build` or one of its children, such as a Cargo build
  script or proc-macro (ADR 0046 §2). The message never suggests changing Smart App Control.

## Where it works

`%LOCALAPPDATA%\PowerTamer\build-cache\`, never touched by an update. One build runs at a time. The
sealed copy and the build files are deleted after a successful build, and each package replaces the
last one.

## Not there yet

Pull requests, branches, edited checkouts and compositions, the shared cache, `[profile.preview]` and
what a preview needs in the manifest stay in #297.

## Tests

`cargo test -p pt-build` covers everything except a real build. The `Source build` workflow does that
one on Windows when the tool or the build identity changes.
