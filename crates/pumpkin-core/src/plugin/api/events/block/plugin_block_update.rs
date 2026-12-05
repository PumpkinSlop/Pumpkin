use pumpkin_macros::Event;
use pumpkin_util::math::position::BlockPos;
use std::sync::Arc;

use crate::world::World;

/// Fired when a neighbour of a block registered through `block-content` changes, after its
/// connect rules ran. Only fired while a plugin listens.
#[derive(Event, Clone)]
pub struct PluginBlockNeighborUpdateEvent {
    pub world: Arc<World>,
    /// Position of the plugin block.
    pub position: BlockPos,
    /// Resource location of the plugin block, e.g. `jos:cable`.
    pub block_key: String,
    /// Current state id of the plugin block.
    pub state_id: u16,
    /// Resource location of the block that caused the update.
    pub source_block_key: String,
}

/// Fired when a tick scheduled with `world.schedule-block-tick` runs on a block registered through
/// `block-content`.
#[derive(Event, Clone)]
pub struct PluginBlockScheduledTickEvent {
    pub world: Arc<World>,
    pub position: BlockPos,
    pub block_key: String,
    pub state_id: u16,
}
