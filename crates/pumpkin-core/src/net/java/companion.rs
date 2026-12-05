//! `PumpkinSlop` companion protocol v2: configuration-phase binding of plugin blocks and items.
//!
//! With runtime (plugin) blocks or items registered, every Java client has to run the `PumpkinSlop`
//! Fabric companion: the server sends `Requirements`, the client answers `ClientInfo` (its slot
//! pool), the server sends `BlockBinding` + `ItemBinding`, the client answers `BindAck`. Clients that
//! do not answer in time (vanilla) or do not fit are disconnected during configuration. Wire format:
//! `client/docs/PROTOCOL.md` ("v2 binding").

use pumpkin_data::block_registry::ShapeDefinition;
use pumpkin_data::item::Item;
use pumpkin_data::{Block, BlockId, BlockStateId};
use sha2::{Digest, Sha256};

pub const S2C_CHANNEL: &str = "pumpkinslop:s2c";
pub const C2S_CHANNEL: &str = "pumpkinslop:c2s";
pub const PROTOCOL_VERSION: i32 = 2;
/// Oldest companion that implements v2 binding.
pub const MIN_MOD_VERSION: &str = "0.3.0";

pub const S2C_REQUIREMENTS: i32 = 16;
pub const S2C_BLOCK_BINDING: i32 = 17;
pub const S2C_ITEM_BINDING: i32 = 18;
pub const C2S_CLIENT_INFO: i32 = 16;
pub const C2S_BIND_ACK: i32 = 17;

/// Seconds a client gets to answer `Requirements` / a binding.
pub const ANSWER_TIMEOUT_SECS: u64 = 10;
const MAX_BYTES: usize = 1_048_576;
const MAX_STRING: usize = 32767;
const MAX_LIST: usize = 65536;

// ---- primitive encoding (PROTOCOL.md "Primitive encoding") ----

#[derive(Default)]
pub struct Writer(pub Vec<u8>);

impl Writer {
    pub fn var_int(&mut self, value: i32) {
        let mut value = value as u32;
        loop {
            if value & !0x7F == 0 {
                self.0.push(value as u8);
                return;
            }
            self.0.push((value as u8 & 0x7F) | 0x80);
            value >>= 7;
        }
    }
    pub fn len(&mut self, len: usize) {
        self.var_int(i32::try_from(len).unwrap_or(i32::MAX));
    }
    pub fn string(&mut self, text: &str) {
        self.len(text.len());
        self.0.extend_from_slice(text.as_bytes());
    }
    pub fn bytes(&mut self, data: &[u8]) {
        self.len(data.len());
        self.0.extend_from_slice(data);
    }
    pub fn bool(&mut self, value: bool) {
        self.0.push(u8::from(value));
    }
    pub fn u8(&mut self, value: u8) {
        self.0.push(value);
    }
    pub fn f32(&mut self, value: f32) {
        self.0.extend_from_slice(&value.to_be_bytes());
    }
    pub fn i32(&mut self, value: i32) {
        self.0.extend_from_slice(&value.to_be_bytes());
    }
}

pub struct Reader<'a>(pub &'a [u8]);

impl Reader<'_> {
    const fn take(&mut self, count: usize) -> Option<&[u8]> {
        if self.0.len() < count {
            return None;
        }
        let (head, tail) = self.0.split_at(count);
        self.0 = tail;
        Some(head)
    }
    pub fn var_int(&mut self) -> Option<i32> {
        let mut value = 0u32;
        for shift in 0..5 {
            let byte = *self.take(1)?.first()?;
            value |= u32::from(byte & 0x7F) << (7 * shift);
            if byte & 0x80 == 0 {
                return Some(value as i32);
            }
        }
        None
    }
    fn len(&mut self, max: usize) -> Option<usize> {
        usize::try_from(self.var_int()?)
            .ok()
            .filter(|len| *len <= max)
    }
    pub fn string(&mut self) -> Option<String> {
        let len = self.len(MAX_STRING)?;
        String::from_utf8(self.take(len)?.to_vec()).ok()
    }
    pub fn bytes(&mut self) -> Option<Vec<u8>> {
        let len = self.len(MAX_BYTES)?;
        Some(self.take(len)?.to_vec())
    }
    pub fn bool(&mut self) -> Option<bool> {
        match *self.take(1)?.first()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
    pub fn strings(&mut self) -> Option<Vec<String>> {
        let count = self.len(MAX_LIST)?;
        (0..count).map(|_| self.string()).collect()
    }
}

// ---- packets ----

/// What the server needs from the client, `S2C Requirements`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Requirements {
    pub vanilla_state_count: i32,
    pub vanilla_block_count: i32,
    pub vanilla_item_count: i32,
    pub needed_states: i32,
    pub needed_items: i32,
}

impl Requirements {
    /// The runtime content registered on this server.
    #[must_use]
    pub fn current() -> Self {
        Self {
            vanilla_state_count: i32::from(BlockStateId::COUNT),
            vanilla_block_count: i32::from(BlockId::COUNT),
            vanilla_item_count: i32::from(Item::vanilla_count()),
            needed_states: BlockStateId::total_count() as i32 - i32::from(BlockStateId::COUNT),
            needed_items: Item::dynamic_id_table().len() as i32,
        }
    }

    /// Whether clients need the companion at all.
    #[must_use]
    pub const fn needs_companion(&self) -> bool {
        self.needed_states > 0 || self.needed_items > 0
    }

    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut w = Writer::default();
        w.var_int(S2C_REQUIREMENTS);
        w.var_int(PROTOCOL_VERSION);
        w.string(MIN_MOD_VERSION);
        w.var_int(self.vanilla_state_count);
        w.var_int(self.vanilla_block_count);
        w.var_int(self.vanilla_item_count);
        w.var_int(self.needed_states);
        w.var_int(self.needed_items);
        w.0
    }
}

/// `C2S ClientInfo`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientInfo {
    pub protocol: i32,
    pub mod_version: String,
    pub state_base: i32,
    pub block_base: i32,
    pub item_base: i32,
    pub state_pool: i32,
    pub item_pool: i32,
    pub mods_with_blocks: Vec<String>,
}

impl ClientInfo {
    /// Body after the packet id.
    #[must_use]
    pub fn decode(reader: &mut Reader<'_>) -> Option<Self> {
        Some(Self {
            protocol: reader.var_int()?,
            mod_version: reader.string()?,
            state_base: reader.var_int()?,
            block_base: reader.var_int()?,
            item_base: reader.var_int()?,
            state_pool: reader.var_int()?,
            item_pool: reader.var_int()?,
            mods_with_blocks: reader.strings()?,
        })
    }

    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut w = Writer::default();
        w.var_int(C2S_CLIENT_INFO);
        w.var_int(self.protocol);
        w.string(&self.mod_version);
        w.var_int(self.state_base);
        w.var_int(self.block_base);
        w.var_int(self.item_base);
        w.var_int(self.state_pool);
        w.var_int(self.item_pool);
        w.len(self.mods_with_blocks.len());
        for name in &self.mods_with_blocks {
            w.string(name);
        }
        w.0
    }

    /// Why this client can not join, `None` when it fits.
    #[must_use]
    pub fn check(&self, req: &Requirements) -> Option<String> {
        if self.protocol != PROTOCOL_VERSION || version_less(&self.mod_version, MIN_MOD_VERSION) {
            return Some(format!(
                "This server needs the PumpkinSlop client {MIN_MOD_VERSION} or newer (protocol {PROTOCOL_VERSION}); you have {} (protocol {}). Please update the mod.",
                self.mod_version, self.protocol
            ));
        }
        if self.state_base != req.vanilla_state_count
            || self.block_base != req.vanilla_block_count
            || self.item_base != req.vanilla_item_count
        {
            return Some(format!(
                "Another client mod registers blocks or items before PumpkinSlop, so block ids do not line up (mods: {}). Remove it to join this server.",
                if self.mods_with_blocks.is_empty() {
                    "unknown".to_string()
                } else {
                    self.mods_with_blocks.join(", ")
                }
            ));
        }
        if self.state_pool < req.needed_states || self.item_pool < req.needed_items {
            return Some(format!(
                "This server has {} plugin block states and {} plugin items; your PumpkinSlop client has room for {} and {}. Please update the mod.",
                req.needed_states, req.needed_items, self.state_pool, self.item_pool
            ));
        }
        None
    }
}

/// `C2S BindAck`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindAck {
    pub ok: bool,
    pub registry_hash: Vec<u8>,
    pub error: String,
}

impl BindAck {
    #[must_use]
    pub fn decode(reader: &mut Reader<'_>) -> Option<Self> {
        Some(Self {
            ok: reader.bool()?,
            registry_hash: reader.bytes()?,
            error: reader.string()?,
        })
    }
}

/// `a < b` for dotted numeric versions (`0.2.10` > `0.2.9`); non-numeric parts count as 0.
#[must_use]
pub fn version_less(a: &str, b: &str) -> bool {
    let parse = |v: &str| -> Vec<u32> {
        v.split(['.', '-', '+'])
            .take(3)
            .map(|part| part.parse().unwrap_or(0))
            .collect()
    };
    parse(a) < parse(b)
}

/// A state's shape from its collision-shape table indices.
fn state_shape(indices: &[u16]) -> ShapeDefinition {
    ShapeDefinition::Boxes(
        indices
            .iter()
            .map(|&i| {
                let b = pumpkin_data::block_registry::collision_shape_box(i);
                [b.min.x, b.min.y, b.min.z, b.max.x, b.max.y, b.max.z]
            })
            .collect(),
    )
}

fn shape_boxes(shape: &ShapeDefinition) -> Vec<[f64; 6]> {
    match shape {
        ShapeDefinition::Empty => Vec::new(),
        ShapeDefinition::FullCube => vec![[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]],
        ShapeDefinition::Boxes(boxes) => boxes.clone(),
    }
}

/// `BlockBinding` and `ItemBinding` bodies after the hash, plus the hash over both.
pub struct Binding {
    pub registry_hash: [u8; 32],
    pub blocks: Vec<u8>,
    pub items: Vec<u8>,
}

impl Binding {
    /// Encodes the runtime blocks and items registered right now.
    #[must_use]
    pub fn current() -> Self {
        let mut shapes: Vec<Vec<[f64; 6]>> = Vec::new();
        let mut shape_index = |shape: &ShapeDefinition| -> i32 {
            let boxes = shape_boxes(shape);
            let index = shapes.iter().position(|s| *s == boxes).unwrap_or_else(|| {
                shapes.push(boxes);
                shapes.len() - 1
            });
            index as i32
        };
        let mut blocks = Writer::default();
        let dynamic = Block::dynamic_blocks();
        blocks.len(dynamic.len());
        for block in &dynamic {
            let Some(info) = block.dynamic_info() else {
                continue;
            };
            let reg = &info.registration;
            blocks.string(block.name);
            blocks.var_int(i32::from(block.states[0].id.as_u16()));
            blocks.var_int(block.states.len() as i32);
            blocks.len(reg.properties.len());
            for property in &reg.properties {
                blocks.string(&property.name);
                let values = property.kind.values();
                blocks.len(values.len());
                for value in values {
                    blocks.string(&value);
                }
            }
            blocks.var_int(i32::from(info.default_state_index()));
            let state = block.default_state;
            blocks.f32(block.hardness);
            blocks.f32(block.blast_resistance);
            blocks.bool(reg.requires_correct_tool);
            blocks.u8(reg.luminance);
            blocks.u8(state.opacity);
            blocks.bool(reg.can_occlude);
            blocks.var_int(shape_index(&reg.collision_shape));
            blocks.var_int(shape_index(&reg.selection_shape));
            blocks.string(&reg.sound_type);
            blocks.f32(block.slipperiness);
            blocks.f32(block.velocity_multiplier);
            blocks.f32(block.jump_velocity_multiplier);
            blocks.bool(reg.replaceable);
            blocks.u8(reg.map_color);
            // Render layer hint: 0 solid, 1 cutout (shapes that do not fill the block).
            blocks.u8(u8::from(!reg.can_occlude));
            blocks.bool(false);
            // Per-state shapes (collision, outline) when shape parts make them differ, else empty.
            if reg.shape_parts.is_empty() {
                blocks.len(0);
            } else {
                blocks.len(block.states.len());
                for state in block.states {
                    blocks.var_int(shape_index(&state_shape(state.collision_shapes)));
                    blocks.var_int(shape_index(&state_shape(state.outline_shapes)));
                }
            }
        }
        let mut body = Writer::default();
        body.len(shapes.len());
        for shape in &shapes {
            body.len(shape.len());
            for b in shape {
                for v in b {
                    body.f32(*v as f32);
                }
            }
        }
        body.0.extend_from_slice(&blocks.0);

        let mut items = Writer::default();
        let keys = Item::dynamic_id_table();
        items.len(keys.len());
        for key in &keys {
            let Some(item) = Item::from_registry_key(key) else {
                continue;
            };
            items.var_int(i32::from(item.id));
            items.string(key);
            let block_state = Block::from_dynamic_item_id(item.id)
                .map_or(-1, |block| i32::from(block.default_state.id.as_u16()));
            items.i32(block_state);
            items.len(item.components.len());
            for (id, component) in item.components {
                items.var_int(i32::from(id.to_id()));
                let mut data = Vec::new();
                let _ =
                    pumpkin_protocol::codec::data_component::serialize(*id, *component, &mut data);
                items.bytes(&data);
            }
        }

        let mut hasher = Sha256::new();
        hasher.update(&body.0);
        hasher.update(&items.0);
        let registry_hash: [u8; 32] = hasher.finalize().into();
        Self {
            registry_hash,
            blocks: body.0,
            items: items.0,
        }
    }

    #[must_use]
    pub fn block_packet(&self) -> Vec<u8> {
        let mut w = Writer::default();
        w.var_int(S2C_BLOCK_BINDING);
        w.bytes(&self.registry_hash);
        w.0.extend_from_slice(&self.blocks);
        w.0
    }

    #[must_use]
    pub fn item_packet(&self) -> Vec<u8> {
        let mut w = Writer::default();
        w.var_int(S2C_ITEM_BINDING);
        w.0.extend_from_slice(&self.items);
        w.0
    }
}

/// Where a client is in the binding exchange.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompanionGate {
    /// Waiting for `ClientInfo`.
    AwaitInfo,
    /// Binding sent, waiting for `BindAck` with this hash.
    AwaitAck([u8; 32]),
}

/// What the connection does with a C2S payload during the gate.
#[derive(Debug, PartialEq, Eq)]
pub enum GateStep {
    /// Send these `pumpkinslop:s2c` payloads and wait for the ack.
    SendBinding(Vec<Vec<u8>>, [u8; 32]),
    /// Binding confirmed, continue configuration.
    Done,
    Kick(String),
    /// Not a gate packet.
    Ignore,
}

/// Advances the gate with one `pumpkinslop:c2s` payload.
#[must_use]
pub fn advance(gate: &CompanionGate, payload: &[u8], req: &Requirements) -> GateStep {
    let mut reader = Reader(payload);
    let Some(id) = reader.var_int() else {
        return GateStep::Ignore;
    };
    match (gate, id) {
        (CompanionGate::AwaitInfo, C2S_CLIENT_INFO) => {
            let Some(info) = ClientInfo::decode(&mut reader) else {
                return GateStep::Kick("Malformed PumpkinSlop ClientInfo".into());
            };
            if let Some(reason) = info.check(req) {
                return GateStep::Kick(reason);
            }
            let binding = Binding::current();
            GateStep::SendBinding(
                vec![binding.block_packet(), binding.item_packet()],
                binding.registry_hash,
            )
        }
        (CompanionGate::AwaitAck(hash), C2S_BIND_ACK) => match BindAck::decode(&mut reader) {
            Some(ack) if ack.ok && ack.registry_hash == hash => GateStep::Done,
            Some(ack) if !ack.ok => GateStep::Kick(format!(
                "Your PumpkinSlop client could not load this server's blocks: {}",
                ack.error
            )),
            Some(_) => GateStep::Kick("PumpkinSlop block binding hash mismatch".into()),
            None => GateStep::Kick("Malformed PumpkinSlop BindAck".into()),
        },
        _ => GateStep::Ignore,
    }
}

/// Kick text for a client that never answered `Requirements`.
#[must_use]
pub fn no_companion_message() -> String {
    format!(
        "This server needs the PumpkinSlop companion mod ({MIN_MOD_VERSION}+, Fabric). Install it to join."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req() -> Requirements {
        Requirements {
            vanilla_state_count: 35723,
            vanilla_block_count: 1286,
            vanilla_item_count: 1658,
            needed_states: 65,
            needed_items: 3,
        }
    }

    fn info() -> ClientInfo {
        ClientInfo {
            protocol: 2,
            mod_version: "0.3.0".into(),
            state_base: 35723,
            block_base: 1286,
            item_base: 1658,
            state_pool: 4096,
            item_pool: 2048,
            mods_with_blocks: vec![],
        }
    }

    #[test]
    fn client_info_round_trips() {
        let encoded = info().encode();
        let mut reader = Reader(&encoded);
        assert_eq!(reader.var_int(), Some(C2S_CLIENT_INFO));
        assert_eq!(ClientInfo::decode(&mut reader), Some(info()));
        assert!(reader.0.is_empty());
    }

    #[test]
    fn mismatches_are_refused_with_a_reason() {
        assert_eq!(info().check(&req()), None);
        let old = ClientInfo {
            mod_version: "0.2.2".into(),
            ..info()
        };
        assert!(old.check(&req()).unwrap().contains("update"));
        let shifted = ClientInfo {
            state_base: 35800,
            mods_with_blocks: vec!["othermod".into()],
            ..info()
        };
        assert!(shifted.check(&req()).unwrap().contains("othermod"));
        let small = ClientInfo {
            state_pool: 10,
            ..info()
        };
        assert!(small.check(&req()).is_some());
    }

    #[test]
    fn versions_compare_numerically() {
        assert!(version_less("0.2.9", "0.3.0"));
        assert!(!version_less("0.3.10", "0.3.2"));
        assert!(!version_less("0.3.0", "0.3.0"));
    }

    #[test]
    fn gate_sends_binding_then_accepts_matching_ack() {
        let step = advance(&CompanionGate::AwaitInfo, &info().encode(), &req());
        let GateStep::SendBinding(packets, hash) = step else {
            panic!("expected binding, got {step:?}");
        };
        assert_eq!(packets.len(), 2);
        let mut ack = Writer::default();
        ack.var_int(C2S_BIND_ACK);
        ack.bool(true);
        ack.bytes(&hash);
        ack.string("");
        assert_eq!(
            advance(&CompanionGate::AwaitAck(hash), &ack.0, &req()),
            GateStep::Done
        );
        let mut bad = Writer::default();
        bad.var_int(C2S_BIND_ACK);
        bad.bool(true);
        bad.bytes(&[0; 32]);
        bad.string("");
        assert!(matches!(
            advance(&CompanionGate::AwaitAck(hash), &bad.0, &req()),
            GateStep::Kick(_)
        ));
    }
}
