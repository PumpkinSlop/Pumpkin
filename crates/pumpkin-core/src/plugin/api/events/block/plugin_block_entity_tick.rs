use pumpkin_macros::Event;
use pumpkin_util::math::position::BlockPos;
use std::sync::Arc;

use crate::world::World;

/// Fired each world tick for a ticking plugin block entity.
#[derive(Event, Clone)]
pub struct PluginBlockEntityTickEvent {
    /// World the block entity is in.
    pub world: Arc<World>,
    /// Block position of the entity.
    pub position: BlockPos,
    /// Registered type name, e.g. `plugin:controller`.
    pub type_name: String,
}

impl PluginBlockEntityTickEvent {
    #[must_use]
    pub const fn new(world: Arc<World>, position: BlockPos, type_name: String) -> Self {
        Self {
            world,
            position,
            type_name,
        }
    }
}
