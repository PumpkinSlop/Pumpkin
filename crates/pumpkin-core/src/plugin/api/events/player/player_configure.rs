use pumpkin_macros::Event;
use uuid::Uuid;

/// Fired after registries and tags, before Finish Configuration.
///
/// Plugins that need to send config-phase custom payloads call
/// [`crate::plugin::config_phase::hold`] during this event (or later) and
/// [`crate::plugin::config_phase::complete`] when they are done.
#[derive(Event, Clone)]
pub struct PlayerConfigureEvent {
    /// Connecting player unique ID.
    pub player_uuid: Uuid,
    /// Connecting player username.
    pub player_name: String,
    /// Java protocol number of the connecting client.
    pub protocol_version: i32,
}

impl PlayerConfigureEvent {
    #[must_use]
    pub const fn new(player_uuid: Uuid, player_name: String, protocol_version: i32) -> Self {
        Self {
            player_uuid,
            player_name,
            protocol_version,
        }
    }
}
