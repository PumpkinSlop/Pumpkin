# regtest plugin

End-to-end check for `block-content` / `item-content` and the stable id table
(`<world>/data/pumpkinslop/registry_ids.dat`). Not part of the workspace.

    cargo build --release --target wasm32-wasip2   # -> target/wasm32-wasip2/release/regtest.wasm

Server config: `[plugins] allow_unsigned = true`, `[plugins.overrides."regtest"] allowed_permissions =
["registry.blocks", "registry.items", "fs.read.data"]`. It logs `REGTEST ...` lines with the ids.
Touch `plugins/data/regtest/flip` to register in reverse order: ids must not change. Remove the
plugin: the server warns about unclaimed placeholders and keeps their ids. Re-add: same ids.

Result 2026-12-04 (Fedora, port 25566): lamp block 1286 / state 35723, cable block 1287 / states
35724..35787, items 1658..1660 on all four runs (fresh, flipped, removed, re-added).
