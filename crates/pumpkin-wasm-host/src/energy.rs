use crate::pumpkin::plugin::common::BlockPos as WitBlockPos;
use crate::pumpkin::plugin::energy::{Host, Storage as WitStorage};
use crate::pumpkin::plugin::world::World;
use pumpkin_core::plugin::energy::{self, Storage, with_energy};
use pumpkin_util::math::position::BlockPos;
use pumpkin_wasm_host_common::state::PluginHostState;
use wasmtime::component::Resource;

const fn from_wit_pos(pos: WitBlockPos) -> BlockPos {
    BlockPos::new(pos.x, pos.y, pos.z)
}

const fn to_wit_storage(storage: Storage) -> WitStorage {
    WitStorage {
        stored: storage.stored,
        capacity: storage.capacity,
        max_insert: storage.max_insert,
        max_extract: storage.max_extract,
    }
}

impl Host for PluginHostState {
    fn set_storage(
        &mut self,
        target_world: Resource<World>,
        pos: WitBlockPos,
        capacity: i64,
        max_insert: i64,
        max_extract: i64,
    ) -> wasmtime::Result<Result<WitStorage, String>> {
        let world = self.get(&target_world)?.clone();
        let pos = from_wit_pos(pos);
        if let Err(err) = energy::require_plugin_block_entity(&world, pos) {
            return Ok(Err(err));
        }
        Ok(with_energy(|registry| {
            registry
                .set_storage(world.uuid, pos, capacity, max_insert, max_extract)
                .map(to_wit_storage)
        }))
    }

    fn get_storage(
        &mut self,
        target_world: Resource<World>,
        pos: WitBlockPos,
    ) -> wasmtime::Result<Option<WitStorage>> {
        let world = self.get(&target_world)?.clone();
        let pos = from_wit_pos(pos);
        Ok(with_energy(|registry| {
            registry.get(world.uuid, pos).map(to_wit_storage)
        }))
    }

    fn insert(
        &mut self,
        target_world: Resource<World>,
        pos: WitBlockPos,
        amount: i64,
    ) -> wasmtime::Result<Result<i64, String>> {
        let world = self.get(&target_world)?.clone();
        let pos = from_wit_pos(pos);
        if let Err(err) = energy::require_plugin_block_entity(&world, pos) {
            return Ok(Err(err));
        }
        Ok(with_energy(|registry| {
            registry.insert(world.uuid, pos, amount)
        }))
    }

    fn extract(
        &mut self,
        target_world: Resource<World>,
        pos: WitBlockPos,
        amount: i64,
    ) -> wasmtime::Result<Result<i64, String>> {
        let world = self.get(&target_world)?.clone();
        let pos = from_wit_pos(pos);
        if let Err(err) = energy::require_plugin_block_entity(&world, pos) {
            return Ok(Err(err));
        }
        Ok(with_energy(|registry| {
            registry.extract(world.uuid, pos, amount)
        }))
    }

    fn transfer(
        &mut self,
        target_world: Resource<World>,
        from: WitBlockPos,
        to: WitBlockPos,
        amount: i64,
    ) -> wasmtime::Result<Result<i64, String>> {
        let world = self.get(&target_world)?.clone();
        let from = from_wit_pos(from);
        let to = from_wit_pos(to);
        if let Err(err) = energy::require_plugin_block_entity(&world, from) {
            return Ok(Err(err));
        }
        if let Err(err) = energy::require_plugin_block_entity(&world, to) {
            return Ok(Err(err));
        }
        Ok(with_energy(|registry| {
            registry.transfer(world.uuid, from, to, amount)
        }))
    }

    fn remove(&mut self, target_world: Resource<World>, pos: WitBlockPos) -> wasmtime::Result<()> {
        let world = self.get(&target_world)?.clone();
        let pos = from_wit_pos(pos);
        with_energy(|registry| registry.remove(world.uuid, pos));
        Ok(())
    }
}
