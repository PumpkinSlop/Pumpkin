//! End-to-end test plugin for `block-content` / `item-content` and the stable id table.
//! Registers in reverse order when `<data>/flip` exists, to prove ids come from the table.
use pumpkin_plugin_api::host::block_content::{
    self, BlockBox, PropertyValue, ShapePart, BlockDefinition, BlockDrops, BlockProperty, BlockShape, ConnectDirection, ConnectRule,
    ConnectTarget, PropertyKind,
};
use pumpkin_plugin_api::host::item_content::{self, ItemDefinition};
use pumpkin_plugin_api::resource_pack;
use pumpkin_plugin_api::{Context, Plugin, PluginMetadata, Result, register_plugin};

struct RegTest;

fn block(key: &str, properties: Vec<BlockProperty>, rules: Vec<ConnectRule>, light: u8) -> BlockDefinition {
    BlockDefinition {
        key: key.into(),
        properties,
        default_state: vec![],
        hardness: 1.5,
        blast_resistance: 6.0,
        requires_correct_tool: false,
        sound_type: "metal".into(),
        luminance: light,
        can_occlude: rules.is_empty(),
        replaceable: false,
        map_color: 0,
        collision_shape: BlockShape::FullCube,
        selection_shape: BlockShape::FullCube,
        shape_parts: vec![],
        connect_rules: rules,
        drops: BlockDrops::SelfItem,
        tags: vec!["minecraft:mineable/pickaxe".into()],
    }
}

fn cable() -> BlockDefinition {
    let sides = [
        ("north", ConnectDirection::North),
        ("south", ConnectDirection::South),
        ("east", ConnectDirection::East),
        ("west", ConnectDirection::West),
        ("up", ConnectDirection::Up),
        ("down", ConnectDirection::Down),
    ];
    let props = sides
        .iter()
        .map(|(name, _)| BlockProperty { name: (*name).into(), kind: PropertyKind::Boolean })
        .collect();
    let rules = sides
        .iter()
        .map(|(name, dir)| ConnectRule {
            property: (*name).into(),
            direction: *dir,
            target: ConnectTarget::SameBlock,
        })
        .collect();
    let bx = |a: [f64; 6]| BlockBox { min_x: a[0], min_y: a[1], min_z: a[2], max_x: a[3], max_y: a[4], max_z: a[5] };
    const L: f64 = 6.0 / 16.0;
    const H: f64 = 10.0 / 16.0;
    let arm = |name: &str, a: [f64; 6]| ShapePart {
        when: vec![PropertyValue { name: name.into(), value: "true".into() }],
        boxes: vec![bx(a)],
    };
    let mut def = block("regtest:cable", props, rules, 0);
    def.collision_shape = BlockShape::Boxes(vec![bx([L, L, L, H, H, H])]);
    def.selection_shape = def.collision_shape.clone();
    def.shape_parts = vec![
        arm("north", [L, L, 0.0, H, H, L]),
        arm("south", [L, L, H, H, H, 1.0]),
        arm("east", [H, L, L, 1.0, H, H]),
        arm("west", [0.0, L, L, L, H, H]),
        arm("up", [L, H, L, H, 1.0, H]),
        arm("down", [L, 0.0, L, H, L, H]),
    ];
    def
}

impl Plugin for RegTest {
    fn new() -> Self {
        Self
    }

    fn metadata(&self) -> PluginMetadata {
        PluginMetadata {
            name: "regtest".into(),
            version: "0.1.0".into(),
            authors: vec!["PumpkinSlop".into()],
            description: "block-content end-to-end test".into(),
            dependencies: vec![],
            permissions: vec![
                "registry.blocks".into(),
                "registry.items".into(),
                "fs.read.data".into(),
            ],
        }
    }

    async fn on_load(&self, ctx: Context) -> Result<()> {
        let flip = ctx.get_data_folder();
        let flip = std::path::Path::new(&flip).join("flip").exists();
        let mut blocks = vec![block("regtest:lamp", vec![], vec![], 15), cable()];
        let mut items = vec!["regtest:lamp", "regtest:cable", "regtest:gem"];
        if flip {
            blocks.reverse();
            items.reverse();
        }
        for def in &blocks {
            let id = block_content::register_block(def).map_err(|e| e.to_string())?;
            tracing::info!("REGTEST block {} id={id}", def.key);
        }
        for key in items {
            let id = item_content::register_item(&ItemDefinition {
                key: key.into(),
                components: vec![],
                max_stack_size: None,
            })
            .map_err(|e| e.to_string())?;
            tracing::info!("REGTEST item {key} id={id}");
        }
        block_content::set_block_item("regtest:lamp", "regtest:lamp").map_err(|e| e.to_string())?;
        block_content::set_block_item("regtest:cable", "regtest:cable").map_err(|e| e.to_string())?;
        for entry in block_content::get_registered_blocks() {
            tracing::info!(
                "REGTEST entry {} id={} base={} states={} item={:?} flip={flip}",
                entry.key, entry.id, entry.base_state_id, entry.state_count, entry.item_id
            );
        }
        build_pack().await?;
        Ok(())
    }
}

const PACK: &[(&str, &str)] = &[
    ("pack.mcmeta", r#"{"pack":{"pack_format":80,"description":"regtest"}}"#),
    ("assets/regtest/blockstates/lamp.json", r#"{"variants":{"":{"model":"minecraft:block/redstone_lamp_on"}}}"#),
    ("assets/regtest/blockstates/cable.json", r#"{"multipart":[
        {"apply":{"model":"minecraft:block/iron_bars_post"}},
        {"when":{"north":"true"},"apply":{"model":"minecraft:block/iron_bars_side"}},
        {"when":{"east":"true"},"apply":{"model":"minecraft:block/iron_bars_side","y":90}},
        {"when":{"south":"true"},"apply":{"model":"minecraft:block/iron_bars_side","y":180}},
        {"when":{"west":"true"},"apply":{"model":"minecraft:block/iron_bars_side","y":270}}]}"#),
];

async fn build_pack() -> Result<()> {
    let builder = resource_pack::create_builder();
    for (path, data) in PACK {
        builder.add_asset(path, data.as_bytes()).map_err(|e| format!("pack {path}: {e}"))?;
    }
    let built = builder.build().await.map_err(|e| format!("pack build: {e}"))?;
    let slots: Vec<&str> = built
        .assets
        .iter()
        .filter(|a| a.path.starts_with("assets/pumpkinslop/"))
        .map(|a| a.path.as_str())
        .collect();
    tracing::info!("REGTEST pack {} url={} assets={} slot_files={}", built.sha1, built.url, built.assets.len(), slots.len());
    Ok(())
}

register_plugin!(RegTest);
