use crate::pumpkin::plugin::plugin_block_entity::Host;
use pumpkin_core::plugin::block_entity::with_plugin_block_entities;
use pumpkin_wasm_host_common::state::PluginHostState;

impl Host for PluginHostState {
    fn register_type(
        &mut self,
        name: String,
        ticking: bool,
    ) -> wasmtime::Result<Result<(), String>> {
        Ok(with_plugin_block_entities(|registry| {
            registry.register_type(name, ticking).map(|_| ())
        }))
    }

    fn is_registered(&mut self, name: String) -> wasmtime::Result<bool> {
        Ok(with_plugin_block_entities(|registry| {
            registry.is_registered(&name)
        }))
    }
}
