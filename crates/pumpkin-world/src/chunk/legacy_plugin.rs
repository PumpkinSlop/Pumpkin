//! One-release migration of the legacy plugin-block overlay (vanilla stand-in in the palette,
//! logical id in `PumpkinPluginBlocks` / Pump records) to real plugin-registered block states.
//!
//! Legacy ids were handed out from the vanilla state count in registration order, one state per
//! block, and only Jack O'Storage used them, so legacy id `35723 + k` is entry `k` of [`LEGACY_PLUGIN_BLOCKS`].
//! Orphans (a `note_block` / `chorus_plant` stand-in whose overlay entry was lost, but which still
//! has a `jos:*` plugin block entity) are converted by the block-entity id.

use std::sync::atomic::{AtomicU64, Ordering};

use pumpkin_data::{Block, BlockStateId};
use pumpkin_util::math::position::BlockPos;
use rustc_hash::FxHashMap;

use super::ChunkData;

/// Legacy registration order of Jack O'Storage v0.1 (`content::BLOCKS`).
pub const LEGACY_PLUGIN_BLOCKS: &[&str] = &[
    "jos:controller",
    "jos:cable",
    "jos:disk_drive",
    "jos:grid",
    "jos:crafting_grid",
    "jos:importer",
    "jos:exporter",
    "jos:interface",
    "jos:external_storage",
    "jos:detector",
    "jos:constructor",
    "jos:destructor",
    "jos:storage_monitor",
    "jos:disk_interface",
    "jos:1k_storage_block",
    "jos:4k_storage_block",
    "jos:16k_storage_block",
    "jos:64k_storage_block",
];

/// Totals since start, for the log and tests.
pub static CONVERTED: AtomicU64 = AtomicU64::new(0);
pub static ORPHANS: AtomicU64 = AtomicU64::new(0);
pub static CHUNKS: AtomicU64 = AtomicU64::new(0);

fn plugin_block(name: &str) -> Option<&'static Block> {
    Block::dynamic_blocks().into_iter().find(|b| b.name == name)
}

fn is_stand_in(state: BlockStateId) -> bool {
    Block::NOTE_BLOCK.states.iter().any(|s| s.id == state)
        || Block::CHORUS_PLANT.states.iter().any(|s| s.id == state)
}

const SIDES: [(&str, i32, i32, i32); 6] = [
    ("north", 0, 0, -1),
    ("south", 0, 0, 1),
    ("east", 1, 0, 0),
    ("west", -1, 0, 0),
    ("up", 0, 1, 0),
    ("down", 0, -1, 0),
];

impl ChunkData {
    fn rel(&self, pos: &BlockPos) -> Option<(usize, i32, usize)> {
        let (x, z) = (pos.0.x - self.x * 16, pos.0.z - self.z * 16);
        ((0..16).contains(&x) && (0..16).contains(&z)).then_some((x as usize, pos.0.y, z as usize))
    }

    /// Converts legacy overlay entries and orphans in this chunk. Returns how many blocks changed.
    /// Does nothing until the plugin block registry is frozen or when the target block is not
    /// registered (the overlay is kept for a later load).
    pub fn migrate_legacy_plugin_blocks(&self) -> usize {
        if !Block::is_dynamic_registry_frozen() {
            return 0;
        }
        let overlay: FxHashMap<BlockPos, u16> = std::mem::take(
            &mut *self
                .plugin_states
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        );
        let mut targets: Vec<(BlockPos, &'static Block)> = Vec::new();
        let mut kept = FxHashMap::default();
        for (pos, legacy) in overlay {
            let name = usize::from(legacy)
                .checked_sub(usize::from(BlockStateId::COUNT))
                .and_then(|k| LEGACY_PLUGIN_BLOCKS.get(k));
            match name.and_then(|n| plugin_block(n)) {
                Some(block) => targets.push((pos, block)),
                None => {
                    kept.insert(pos, legacy);
                }
            }
        }
        let mut orphans = 0u64;
        {
            let entities = self
                .pending_block_entities
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            for (pos, nbt) in entities.iter() {
                let Some(id) = nbt.get_string("id") else {
                    continue;
                };
                if !id.starts_with("jos:") || targets.iter().any(|(p, _)| p == pos) {
                    continue;
                }
                let Some((x, y, z)) = self.rel(pos) else {
                    continue;
                };
                let Some(current) = self.section.get_block_absolute_y(x, y, z) else {
                    continue;
                };
                if is_stand_in(current)
                    && let Some(block) = plugin_block(id)
                {
                    targets.push((*pos, block));
                    orphans += 1;
                }
            }
        }
        let had_kept = !kept.is_empty();
        if had_kept {
            *self
                .plugin_states
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = kept;
        }
        if targets.is_empty() {
            return 0;
        }
        let jos_at: FxHashMap<BlockPos, &'static Block> = targets.iter().copied().collect();
        for (pos, block) in &targets {
            let Some((x, y, z)) = self.rel(pos) else {
                continue;
            };
            let mut state = block.default_state.id;
            if block.name == "jos:cable"
                && let Some(info) = block.dynamic_info()
            {
                let props: Vec<(&str, &str)> = SIDES
                    .iter()
                    .map(|(name, dx, dy, dz)| {
                        let n = BlockPos::new(pos.0.x + dx, pos.0.y + dy, pos.0.z + dz);
                        (
                            *name,
                            if jos_at.contains_key(&n) {
                                "true"
                            } else {
                                "false"
                            },
                        )
                    })
                    .collect();
                let index = info.index_from_props(&props);
                if let Some(s) = block.states.get(usize::from(index)) {
                    state = s.id;
                }
            }
            self.section.set_block_absolute_y(x, y, z, state);
        }
        self.dirty.store(true, Ordering::Relaxed);
        let converted = targets.len() as u64;
        CONVERTED.fetch_add(converted - orphans, Ordering::Relaxed);
        ORPHANS.fetch_add(orphans, Ordering::Relaxed);
        CHUNKS.fetch_add(1, Ordering::Relaxed);
        tracing::info!(
            "Migrated {converted} legacy plugin blocks ({orphans} orphans) in chunk {},{}",
            self.x,
            self.z
        );
        targets.len()
    }
}
