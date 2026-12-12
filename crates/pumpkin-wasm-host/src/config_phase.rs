use crate::pumpkin::plugin::{config_phase::Host, uuid::Uuid};
use crate::uuid::UuidExt;
use pumpkin_core::plugin::config_phase;
use pumpkin_wasm_host_common::state::PluginHostState;

impl Host for PluginHostState {
    fn hold(&mut self, player_uuid: Uuid) -> wasmtime::Result<Result<(), String>> {
        Ok(config_phase::hold(Uuid::from_wit(&player_uuid)))
    }

    fn complete(&mut self, player_uuid: Uuid) -> wasmtime::Result<Result<(), String>> {
        Ok(config_phase::complete(Uuid::from_wit(&player_uuid)))
    }

    fn send_custom_payload(
        &mut self,
        player_uuid: Uuid,
        channel: String,
        data: Vec<u8>,
    ) -> wasmtime::Result<Result<(), String>> {
        Ok(config_phase::send_custom_payload(
            Uuid::from_wit(&player_uuid),
            channel,
            data,
        ))
    }
}
