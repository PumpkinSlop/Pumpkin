# PumpkinSlop fork

This is PumpkinSlop's maintained fork of [Pumpkin-MC/Pumpkin](https://github.com/Pumpkin-MC/Pumpkin).
Upstream `CONTRIBUTING.md` and `AGENTS.md` still describe how Pumpkin itself is developed. This
file is the fork overlay: what we keep local, what we send upstream, and who opens those PRs.

## Tracking upstream

Add the upstream remote once per clone:

```bash
git remote add upstream https://github.com/Pumpkin-MC/Pumpkin.git
```

Update this fork by fetching and merging (or fast-forwarding) `upstream/master`. Do not rebase,
cherry-pick-as-rewrite, or otherwise rewrite upstream history.

This tree last matched upstream `master` at `9b717d9a` (`fix(bot): update Peaceful minecart fixture`).

## Fork-only vs upstream-bound changes

Keep the two kinds of work in separate commits so an upstream merge is a conflict in a few
known files, not a tangle.

**Fork-only** (do not send to Pumpkin-MC/Pumpkin):

- Default-on v0.2 plugin ABI (`plugin-v0_2` on `pumpkin`, `v0_2` default on `pumpkin-wasm-host`)
- v0.1 plugin host disabled unless `--features v0_1` is passed to `pumpkin-wasm-host`
- This file
- Fork-specific CI under `.github/workflows/fork.yml`
- Windows/macOS/Android/Nix CI jobs disabled (`if: false`) until Linux is stable

**Upstream-bound** (bug fixes, vanilla parity, features Pumpkin should have):

- Land them in their own conventional-commit commits, without mixing in the ABI default or this file
- Dan opens the PR against Pumpkin-MC/Pumpkin personally

## Pull requests

- Open PRs against **PumpkinSlop/Pumpkin** only
- Do **not** open PRs against Pumpkin-MC/Pumpkin
- Upstream PRs are opened by Dan personally, following `CONTRIBUTING.md`
- Ignore `CONTRIBUTING.md` instructions about adding emoji to PR titles, including `🤖🤖🤖`

## Plugin ABI (v0.2-only)

A default `cargo build -p pumpkin` (and `cargo build --release`) enables the v0.2 Wasm plugin
host and does not link the v0.1 host. A guest that exports `pumpkin:plugin/metadata@0.1.x` is
rejected at load time.

The `pumpkin-wasm-host-v0_1` crate stays a workspace member so merging upstream does not delete
it. It is optional on `pumpkin-wasm-host`. Restore v0.1 in a local experiment with
`--features pumpkin-wasm-host/v0_1` (and do not ship that as this fork's default).

Guest plugins should target `pumpkin-plugin-api-v0_2`. The sample `sdk_helpers` example
builds for `wasm32-wasip2` and loads on this fork. Upstream's in-tree v0.2 fixture tests still
compile for `wasm32-wasip3` because they exercise async WASI 0.3 imports.

## CI

Upstream workflows under `.github/workflows/` are inherited (format, clippy, tests, GameTest,
multi-platform builds). `.github/workflows/fork.yml` is extra: default-feature pumpkin build
plus a sample v0.2 guest plugin.

This fork's merge gates are Linux x64 tests, clippy, fmt, WIT validation, typos, GameTests,
and the fork v0.2 host job.

Windows, macOS, Android, and Nix jobs are disabled on every trigger (pull_request, push,
schedule, workflow_dispatch) until the port is stable on Linux. Those jobs use `if: false`,
and the rust test matrices in `.github/scripts/ci_packages.py` are Linux x64 only. Do not
send this upstream.

To re-enable a job: drop its `if: false` (or restore the original `if:` from the matching
file on Pumpkin-MC/Pumpkin) and put the Windows/macOS rows back in the matrices in
`.github/scripts/ci_packages.py`, `.github/workflows/rust.yml`, `.github/workflows/nightly.yml`,
and `.github/workflows/release.yml`.
