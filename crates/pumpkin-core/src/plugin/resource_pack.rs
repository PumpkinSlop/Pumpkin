use std::collections::BTreeMap;
use std::io::{Cursor, Write};
use std::net::SocketAddr;
use std::sync::{Arc, OnceLock};

use axum::Router;
use axum::extract::Path;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use dashmap::DashMap;
use pumpkin_config::resource_pack::PluginResourcePackConfig;
use sha1::Sha1;
use sha2::Digest;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;
use tracing::{error, info};
use uuid::Uuid;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

const MAX_ASSET_BYTES: usize = 16 * 1024 * 1024;
const MAX_ASSETS: usize = 4096;
const MAX_PATH_LEN: usize = 256;
const MAX_ZIP_BYTES: usize = 64 * 1024 * 1024;

/// One file in a built pack, keyed by the SHA-1 of its raw bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HashedAsset {
    /// Path inside the zip.
    pub path: String,
    /// 40-character lowercase hex SHA-1 of the file bytes.
    pub sha1: String,
    /// HTTP URL for this file.
    pub url: String,
    /// Size of the file bytes.
    pub size: u64,
}

/// A zip stored for HTTP download.
#[derive(Clone)]
pub struct BuiltPluginPack {
    /// Random id assigned the first time this SHA-1 is stored.
    pub id: Uuid,
    /// 40-character lowercase hex SHA-1 of [`Self::bytes`].
    pub sha1: String,
    /// URL advertised to clients.
    pub url: String,
    /// Zip contents.
    pub bytes: Arc<[u8]>,
    /// Per-file hashes, sorted by path.
    pub assets: Arc<[HashedAsset]>,
}

/// Content-addressed store of plugin-built resource packs and files.
pub struct PluginPackRegistry {
    packs: DashMap<String, BuiltPluginPack>,
    files: DashMap<String, Arc<[u8]>>,
}

static PLUGIN_PACKS: OnceLock<PluginPackRegistry> = OnceLock::new();

/// Process-wide pack store, keyed by SHA-1.
#[must_use]
pub fn plugin_packs() -> &'static PluginPackRegistry {
    PLUGIN_PACKS.get_or_init(PluginPackRegistry::new)
}

impl PluginPackRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self {
            packs: DashMap::new(),
            files: DashMap::new(),
        }
    }

    /// Stores `bytes` under its SHA-1. A second insert of the same hash returns the first pack.
    #[must_use]
    pub fn insert(
        &self,
        sha1: String,
        bytes: Vec<u8>,
        url: String,
        assets: Vec<HashedAsset>,
    ) -> BuiltPluginPack {
        if let Some(existing) = self.packs.get(&sha1) {
            return existing.clone();
        }
        let pack = BuiltPluginPack {
            id: Uuid::new_v4(),
            sha1: sha1.clone(),
            url,
            bytes: bytes.into(),
            assets: assets.into(),
        };
        self.packs.insert(sha1, pack.clone());
        pack
    }

    /// Stores file bytes under their SHA-1. Identical content keeps the first copy.
    pub fn insert_file(&self, sha1: String, bytes: Vec<u8>) {
        self.files.entry(sha1).or_insert_with(|| bytes.into());
    }

    #[must_use]
    pub fn get(&self, sha1: &str) -> Option<BuiltPluginPack> {
        self.packs.get(sha1).map(|entry| entry.clone())
    }

    #[must_use]
    pub fn get_file(&self, sha1: &str) -> Option<Arc<[u8]>> {
        self.files.get(sha1).map(|entry| Arc::clone(&entry))
    }
}

impl Default for PluginPackRegistry {
    fn default() -> Self {
        Self::new()
    }
}

/// Rejects paths that would escape the zip or overflow host limits.
pub fn validate_asset_path(path: &str) -> Result<(), String> {
    if path.is_empty() {
        return Err("asset path is empty".into());
    }
    if path.len() > MAX_PATH_LEN {
        return Err("asset path is too long".into());
    }
    if path.starts_with('/') || path.starts_with('\\') {
        return Err("asset path must be relative".into());
    }
    if path.contains('\\') {
        return Err("asset path must use '/' separators".into());
    }
    for component in path.split('/') {
        if component.is_empty() || component == "." || component == ".." {
            return Err("asset path must not contain empty, '.', or '..' components".into());
        }
    }
    Ok(())
}

/// Adds `data` at `path`, replacing a previous file at the same path.
pub fn add_asset(
    assets: &mut BTreeMap<String, Vec<u8>>,
    path: String,
    data: Vec<u8>,
) -> Result<(), String> {
    validate_asset_path(&path)?;
    if data.len() > MAX_ASSET_BYTES {
        return Err("asset is larger than 16 MiB".into());
    }
    if !assets.contains_key(&path) && assets.len() >= MAX_ASSETS {
        return Err("too many assets in this pack".into());
    }
    assets.insert(path, data);
    Ok(())
}

/// Zips `assets` with deflate. Paths are written in sorted order for a stable SHA-1.
pub fn zip_assets(assets: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, String> {
    if assets.is_empty() {
        return Err("pack has no assets".into());
    }
    if !assets.contains_key("pack.mcmeta") {
        return Err("pack.mcmeta is required".into());
    }

    let mut cursor = Cursor::new(Vec::new());
    let mut zip = ZipWriter::new(&mut cursor);
    let options = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(
            zip::DateTime::from_date_and_time(2000, 1, 1, 0, 0, 0).unwrap_or_default(),
        );
    for (path, data) in assets {
        zip.start_file(path, options)
            .map_err(|err| format!("failed to add {path} to zip: {err}"))?;
        zip.write_all(data)
            .map_err(|err| format!("failed to write {path} to zip: {err}"))?;
    }
    zip.finish()
        .map_err(|err| format!("failed to finish resource pack zip: {err}"))?;
    let bytes = cursor.into_inner();
    if bytes.len() > MAX_ZIP_BYTES {
        return Err("zip is larger than 64 MiB".into());
    }
    Ok(bytes)
}

/// Lowercase hex SHA-1 of `bytes`.
#[must_use]
pub fn sha1_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha1::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

fn public_base(config: &PluginResourcePackConfig) -> Result<String, String> {
    if !config.public_url.is_empty() {
        Ok(config.public_url.trim_end_matches('/').to_string())
    } else if !config.bind.is_empty() {
        Ok(format!("http://{}", config.bind))
    } else {
        Err(
            "plugin resource pack HTTP is disabled: set resource_pack.plugin.bind or resource_pack.plugin.public_url"
                .into(),
        )
    }
}

/// Client download URL for a pack with this SHA-1.
pub fn pack_url(config: &PluginResourcePackConfig, sha1: &str) -> Result<String, String> {
    Ok(format!(
        "{}/resource-packs/{sha1}.zip",
        public_base(config)?
    ))
}

/// Client download URL for a single file with this SHA-1.
pub fn asset_url(config: &PluginResourcePackConfig, sha1: &str) -> Result<String, String> {
    Ok(format!("{}/resource-assets/{sha1}", public_base(config)?))
}

/// Hashes each file, stores the bytes, and returns path/sha1/url in path order.
pub fn store_hashed_assets(
    assets: &BTreeMap<String, Vec<u8>>,
    config: &PluginResourcePackConfig,
) -> Result<Vec<HashedAsset>, String> {
    let registry = plugin_packs();
    let mut hashed = Vec::with_capacity(assets.len());
    for (path, data) in assets {
        let sha1 = sha1_hex(data);
        let url = asset_url(config, &sha1)?;
        registry.insert_file(sha1.clone(), data.clone());
        hashed.push(HashedAsset {
            path: path.clone(),
            sha1,
            url,
            size: data.len() as u64,
        });
    }
    Ok(hashed)
}

/// Serves stored packs until `stop` is cancelled.
pub async fn serve_plugin_resource_packs(bind: SocketAddr, stop: CancellationToken) {
    let listener = match TcpListener::bind(bind).await {
        Ok(listener) => listener,
        Err(err) => {
            error!("Failed to bind plugin resource pack HTTP on {bind}: {err}");
            return;
        }
    };
    let actual = listener.local_addr().unwrap_or(bind);
    info!("Plugin resource pack HTTP is listening on {actual}");

    let app = Router::new()
        .route("/resource-packs/{file}", get(get_pack))
        .route("/resource-assets/{file}", get(get_asset));
    let server = axum::serve(listener, app).with_graceful_shutdown(async move {
        stop.cancelled().await;
    });
    if let Err(err) = server.await {
        error!("Plugin resource pack HTTP ended: {err}");
    }
}

fn parse_sha1_hex(file: &str) -> Option<String> {
    if file.len() != 40 || !file.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(file.to_ascii_lowercase())
}

async fn get_pack(Path(file): Path<String>) -> Response {
    let Some(sha1) = parse_sha1_hex(file.strip_suffix(".zip").unwrap_or(&file)) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    plugin_packs().get(&sha1).map_or_else(
        || StatusCode::NOT_FOUND.into_response(),
        |pack| {
            (
                [(header::CONTENT_TYPE, "application/zip")],
                pack.bytes.to_vec(),
            )
                .into_response()
        },
    )
}

async fn get_asset(Path(file): Path<String>) -> Response {
    let Some(sha1) = parse_sha1_hex(&file) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    plugin_packs().get_file(&sha1).map_or_else(
        || StatusCode::NOT_FOUND.into_response(),
        |bytes| {
            (
                [(header::CONTENT_TYPE, "application/octet-stream")],
                bytes.to_vec(),
            )
                .into_response()
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_mcmeta() -> Vec<u8> {
        br#"{"pack":{"pack_format":22,"description":"test"}}"#.to_vec()
    }

    #[test]
    fn zip_is_deterministic_and_hashed() {
        let mut assets = BTreeMap::new();
        add_asset(&mut assets, "pack.mcmeta".into(), sample_mcmeta()).unwrap();
        add_asset(
            &mut assets,
            "assets/minecraft/models/item/test.json".into(),
            b"{}".to_vec(),
        )
        .unwrap();
        let first = zip_assets(&assets).unwrap();
        let second = zip_assets(&assets).unwrap();
        assert_eq!(first, second);
        let digest = sha1_hex(&first);
        assert_eq!(digest.len(), 40);
        assert!(digest.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn missing_mcmeta_is_rejected() {
        let mut assets = BTreeMap::new();
        add_asset(&mut assets, "assets/foo.png".into(), vec![0, 1, 2]).unwrap();
        assert!(zip_assets(&assets).unwrap_err().contains("pack.mcmeta"));
    }

    #[test]
    fn parent_path_is_rejected() {
        let mut assets = BTreeMap::new();
        assert!(add_asset(&mut assets, "../secret".into(), vec![1]).is_err());
        assert!(add_asset(&mut assets, "assets/../x".into(), vec![1]).is_err());
    }

    #[test]
    fn pack_url_uses_public_url_then_bind() {
        let config = PluginResourcePackConfig {
            bind: "0.0.0.0:8081".into(),
            public_url: "http://play.example:8081/".into(),
        };
        assert_eq!(
            pack_url(&config, "abc").unwrap(),
            "http://play.example:8081/resource-packs/abc.zip"
        );
        let bind_only = PluginResourcePackConfig {
            bind: "127.0.0.1:9".into(),
            public_url: String::new(),
        };
        assert_eq!(
            pack_url(&bind_only, "abc").unwrap(),
            "http://127.0.0.1:9/resource-packs/abc.zip"
        );
        let disabled = PluginResourcePackConfig::default();
        assert!(pack_url(&disabled, "abc").is_err());
    }

    #[test]
    fn hashed_assets_are_content_addressed() {
        let config = PluginResourcePackConfig {
            bind: "127.0.0.1:9".into(),
            public_url: String::new(),
        };
        let mut assets = BTreeMap::new();
        add_asset(&mut assets, "pack.mcmeta".into(), sample_mcmeta()).unwrap();
        add_asset(&mut assets, "assets/a.json".into(), b"{}".to_vec()).unwrap();
        add_asset(&mut assets, "assets/b.json".into(), b"{}".to_vec()).unwrap();
        let hashed = store_hashed_assets(&assets, &config).unwrap();
        assert_eq!(hashed.len(), 3);
        assert_eq!(hashed[0].path, "assets/a.json");
        assert_eq!(hashed[1].path, "assets/b.json");
        assert_eq!(hashed[0].sha1, hashed[1].sha1);
        assert_eq!(hashed[0].url, hashed[1].url);
        assert_ne!(hashed[0].sha1, hashed[2].sha1);
        assert_eq!(
            hashed[0].url,
            format!("http://127.0.0.1:9/resource-assets/{}", hashed[0].sha1)
        );
        let stored = plugin_packs().get_file(&hashed[0].sha1).unwrap();
        assert_eq!(&*stored, b"{}");
    }
}
