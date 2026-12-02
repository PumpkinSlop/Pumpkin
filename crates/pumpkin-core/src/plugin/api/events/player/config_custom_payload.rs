use bytes::Bytes;
use pumpkin_macros::Event;
use uuid::Uuid;

/// Fired when a connecting Java client sends a config-phase custom payload.
#[derive(Event, Clone)]
pub struct ConfigCustomPayloadEvent {
    /// Connecting player unique ID.
    pub player_uuid: Uuid,
    /// Payload channel identifier.
    pub channel: String,
    /// Raw payload data.
    pub data: Bytes,
}

impl ConfigCustomPayloadEvent {
    #[must_use]
    pub const fn new(player_uuid: Uuid, channel: String, data: Bytes) -> Self {
        Self {
            player_uuid,
            channel,
            data,
        }
    }
}
