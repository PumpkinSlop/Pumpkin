use crate::pumpkin::plugin::item_registry::{Host, PluginItem as WitPluginItem};
use pumpkin_core::plugin::item_registry::with_plugin_items;
use pumpkin_wasm_host_common::state::PluginHostState;

fn to_wit_item(item: pumpkin_core::plugin::item_registry::PluginItem) -> WitPluginItem {
    WitPluginItem {
        name: item.name,
        vanilla_base: item.vanilla_base,
        vanilla_base_id: item.vanilla_base_id,
        item_model: item.item_model,
    }
}

impl Host for PluginHostState {
    fn register_item(
        &mut self,
        name: String,
        vanilla_base: String,
        item_model: Option<String>,
    ) -> wasmtime::Result<Result<WitPluginItem, String>> {
        Ok(with_plugin_items(|registry| {
            registry
                .register_item(name, &vanilla_base, item_model)
                .map(to_wit_item)
        }))
    }

    fn get_by_name(&mut self, name: String) -> wasmtime::Result<Option<WitPluginItem>> {
        Ok(with_plugin_items(|registry| {
            registry.get(&name).cloned().map(to_wit_item)
        }))
    }
}
