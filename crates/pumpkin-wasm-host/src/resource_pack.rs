use super::AccessorExt;
use crate::pumpkin::plugin::resource_pack::{
    BuiltPack as WitBuiltPack, HashedAsset as WitHashedAsset, Host, HostPackBuilder,
    HostPackBuilderWithStore, PackBuilder as WitPackBuilder,
};
use crate::uuid::UuidExt;
use crate::{pumpkin, run_blocking};
use pumpkin_core::plugin::resource_pack::{
    add_asset, pack_url, plugin_packs, sha1_hex, store_hashed_assets, zip_assets,
};
use pumpkin_wasm_host_common::state::PluginHostState;
use std::collections::BTreeMap;
use wasmtime::component::{Accessor, HasSelf, Resource};

fn to_wit_built_pack(pack: pumpkin_core::plugin::resource_pack::BuiltPluginPack) -> WitBuiltPack {
    WitBuiltPack {
        id: pumpkin::plugin::uuid::Uuid::to_wit(&pack.id),
        sha1: pack.sha1,
        url: pack.url,
        size: pack.bytes.len() as u64,
        assets: pack
            .assets
            .iter()
            .map(|asset| WitHashedAsset {
                path: asset.path.clone(),
                sha1: asset.sha1.clone(),
                url: asset.url.clone(),
                size: asset.size,
            })
            .collect(),
    }
}

impl Host for PluginHostState {
    fn create_builder(&mut self) -> wasmtime::Result<Resource<WitPackBuilder>> {
        self.add(BTreeMap::new())
    }

    fn get_by_sha1(&mut self, sha1: String) -> wasmtime::Result<Option<WitBuiltPack>> {
        Ok(plugin_packs()
            .get(&sha1.to_ascii_lowercase())
            .map(to_wit_built_pack))
    }
}

impl HostPackBuilder for PluginHostState {
    fn add_asset(
        &mut self,
        res: Resource<WitPackBuilder>,
        path: String,
        data: Vec<u8>,
    ) -> wasmtime::Result<Result<(), String>> {
        let assets = self.get_mut(&res)?;
        Ok(add_asset(assets, path, data))
    }

    fn drop(&mut self, rep: Resource<WitPackBuilder>) -> wasmtime::Result<()> {
        self.drop(rep)
    }
}

impl HostPackBuilderWithStore<PluginHostState> for HasSelf<PluginHostState> {
    async fn build(
        accessor: &Accessor<PluginHostState, Self>,
        res: Resource<WitPackBuilder>,
    ) -> wasmtime::Result<Result<WitBuiltPack, String>> {
        let mut assets = accessor.get_res(&res)?;
        pumpkin_core::plugin::slot_pack::add_slot_blockstates(&mut assets);
        let config = accessor.with(|mut host| -> wasmtime::Result<_> {
            Ok(host
                .get()
                .server
                .as_ref()
                .map(|server| server.advanced_config.resource_pack.plugin.clone()))
        })?;
        let Some(config) = config else {
            return Ok(Err("server is not available".into()));
        };

        let zipped = run_blocking(accessor, move || {
            let hashed = store_hashed_assets(&assets, &config)?;
            let bytes = zip_assets(&assets)?;
            let sha1 = sha1_hex(&bytes);
            let url = pack_url(&config, &sha1)?;
            Ok::<_, String>((sha1, bytes, url, hashed))
        })
        .await?;

        match zipped {
            Ok((sha1, bytes, url, hashed)) => {
                let pack = plugin_packs().insert(sha1, bytes, url, hashed);
                Ok(Ok(to_wit_built_pack(pack)))
            }
            Err(err) => Ok(Err(err)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_asset_rejects_parent_paths() {
        let mut state = PluginHostState::new();
        let builder = Host::create_builder(&mut state).expect("builder");
        let result = HostPackBuilder::add_asset(
            &mut state,
            Resource::new_borrow(builder.rep()),
            "../secret".into(),
            vec![1],
        )
        .expect("call");
        assert!(result.is_err());
        HostPackBuilder::drop(&mut state, builder).expect("drop");
    }
}
