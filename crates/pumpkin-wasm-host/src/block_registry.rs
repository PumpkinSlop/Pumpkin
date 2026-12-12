use crate::pumpkin::plugin::block_registry::{
    FallbackKind as WitFallbackKind, Host, PluginBlockState as WitPluginBlockState,
};
use pumpkin_core::plugin::block_registry::{FallbackKind, PluginBlockState, with_plugin_blocks};
use pumpkin_wasm_host_common::state::PluginHostState;

const fn from_wit_kind(kind: WitFallbackKind) -> FallbackKind {
    match kind {
        WitFallbackKind::FullBlock => FallbackKind::FullBlock,
        WitFallbackKind::Cable => FallbackKind::Cable,
    }
}

fn to_wit_state(state: PluginBlockState) -> WitPluginBlockState {
    WitPluginBlockState {
        id: state.id,
        fallback_id: state.fallback_id,
        name: state.name,
        properties: state.properties,
    }
}

impl Host for PluginHostState {
    fn register_block(
        &mut self,
        name: String,
        states: Vec<Vec<(String, String)>>,
        kind: WitFallbackKind,
    ) -> wasmtime::Result<Result<Vec<WitPluginBlockState>, String>> {
        Ok(with_plugin_blocks(|registry| {
            registry
                .register_block(name, states, from_wit_kind(kind))
                .map(|states| states.into_iter().map(to_wit_state).collect())
        }))
    }

    fn get_by_id(&mut self, id: u16) -> wasmtime::Result<Option<WitPluginBlockState>> {
        Ok(with_plugin_blocks(|registry| {
            registry.get_by_id(id).map(to_wit_state)
        }))
    }

    fn get_by_name(&mut self, name: String) -> wasmtime::Result<Vec<WitPluginBlockState>> {
        Ok(with_plugin_blocks(|registry| {
            registry
                .get_by_name(&name)
                .into_iter()
                .map(to_wit_state)
                .collect()
        }))
    }

    fn fallback_id(&mut self, state_id: u16) -> wasmtime::Result<u16> {
        Ok(with_plugin_blocks(|registry| {
            registry.fallback_id(state_id)
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_full_block_allocates_above_vanilla() {
        let mut state = PluginHostState::new();
        let states = Host::register_block(
            &mut state,
            "test:host-block".into(),
            vec![Vec::new()],
            WitFallbackKind::FullBlock,
        )
        .expect("call")
        .expect("register");
        assert_eq!(states.len(), 1);
        assert!(states[0].id >= pumpkin_data::BlockStateId::COUNT);
        assert_eq!(
            Host::fallback_id(&mut state, states[0].id).expect("fallback"),
            states[0].fallback_id
        );
    }
}
