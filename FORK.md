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

This tree last matched upstream `master` at `6f6321a8` (tag `0.3.0+26.4-26.70`, Minecraft 26.4).

## Fork-only vs upstream-bound changes

Keep the two kinds of work in separate commits so an upstream merge is a conflict in a few
known files, not a tangle.

**Fork-only** (do not send to Pumpkin-MC/Pumpkin):

- Plugin-registered blocks/items, plugin recipes, energy, resource-pack, overlay and companion channel APIs (v0.2 WIT additions)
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

Since upstream 0.3.0 (#4877, #4899) upstream itself is v0.2-only: the v0.1 host and API are gone,
`pumpkin-plugin-api-v0_2` was renamed to `pumpkin-plugin-api` and `pumpkin-wasm-host-v0_2` was folded
into `pumpkin-wasm-host`. The host links only WASI 0.3 (`wasmtime_wasi::p3`), so a guest that
imports `wasi:*@0.2.x` fails to instantiate.

Guest plugins depend on `pumpkin-plugin-api` (this fork's git rev) and build for `wasm32-wasip3`.

## CI

Upstream workflows under `.github/workflows/` are inherited (format, clippy, tests, GameTest,
multi-platform builds). `.github/workflows/fork.yml` is extra: default-feature pumpkin build
plus a sample v0.2 guest plugin built for `wasm32-wasip3`.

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
