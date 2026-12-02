use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use tokio::sync::{Notify, mpsc};
use uuid::Uuid;

const MAX_CHANNEL_LEN: usize = 128;
const MAX_PAYLOAD: usize = 1_048_576;

/// Config-phase custom payload queued for a connecting Java client.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigOutgoing {
    pub channel: String,
    pub data: Vec<u8>,
}

struct Session {
    tx: mpsc::UnboundedSender<ConfigOutgoing>,
    notify: Arc<Notify>,
    hold_count: AtomicU32,
}

/// Process-wide config-phase sessions keyed by player uuid.
static SESSIONS: OnceLock<Mutex<HashMap<Uuid, Session>>> = OnceLock::new();

fn with_sessions<R>(f: impl FnOnce(&mut HashMap<Uuid, Session>) -> R) -> R {
    let mut sessions = SESSIONS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    f(&mut sessions)
}

/// Opens a session so plugins can hold Finish Configuration and send payloads.
#[must_use]
pub fn open_session(uuid: Uuid) -> (mpsc::UnboundedReceiver<ConfigOutgoing>, Arc<Notify>) {
    let (tx, rx) = mpsc::unbounded_channel();
    let notify = Arc::new(Notify::new());
    with_sessions(|sessions| {
        sessions.insert(
            uuid,
            Session {
                tx,
                notify: Arc::clone(&notify),
                hold_count: AtomicU32::new(0),
            },
        );
    });
    (rx, notify)
}

/// True when a session is open and at least one hold is outstanding.
#[must_use]
pub fn is_held(uuid: Uuid) -> bool {
    with_sessions(|sessions| {
        sessions
            .get(&uuid)
            .is_some_and(|session| session.hold_count.load(Ordering::SeqCst) > 0)
    })
}

/// Drops the session. Further hold/complete/send calls fail.
pub fn close_session(uuid: Uuid) {
    with_sessions(|sessions| {
        sessions.remove(&uuid);
    });
}

/// Delay Finish Configuration until a matching [`complete`].
pub fn hold(uuid: Uuid) -> Result<(), String> {
    with_sessions(|sessions| {
        let session = sessions
            .get(&uuid)
            .ok_or_else(|| "no config-phase session for this player".to_string())?;
        session.hold_count.fetch_add(1, Ordering::SeqCst);
        Ok(())
    })
}

/// Release one [`hold`]. Notifies the pending connection when the last hold drops.
pub fn complete(uuid: Uuid) -> Result<(), String> {
    with_sessions(|sessions| {
        let session = sessions
            .get(&uuid)
            .ok_or_else(|| "no config-phase session for this player".to_string())?;
        session
            .hold_count
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .map_or_else(
                |_| Err("no matching config-phase hold".into()),
                |prev| {
                    if prev == 1 {
                        session.notify.notify_waiters();
                    }
                    Ok(())
                },
            )
    })
}

/// Queue a config-phase custom payload for the connecting client.
pub fn send_custom_payload(uuid: Uuid, channel: String, data: Vec<u8>) -> Result<(), String> {
    validate_channel(&channel)?;
    if data.len() > MAX_PAYLOAD {
        return Err("config-phase payload exceeds 1 MiB".into());
    }
    with_sessions(|sessions| {
        let session = sessions
            .get(&uuid)
            .ok_or_else(|| "no config-phase session for this player".to_string())?;
        session
            .tx
            .send(ConfigOutgoing { channel, data })
            .map_err(|_| "config-phase session is closed".to_string())?;
        session.notify.notify_waiters();
        Ok(())
    })
}

fn validate_channel(channel: &str) -> Result<(), String> {
    if channel.is_empty() || channel.len() > MAX_CHANNEL_LEN {
        return Err("config-phase channel is empty or too long".into());
    }
    let Some((namespace, path)) = channel.split_once(':') else {
        return Err("config-phase channel must be namespaced, e.g. 'plugin:registry'".into());
    };
    if namespace.is_empty() || path.is_empty() {
        return Err("config-phase channel namespace and path must be non-empty".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_uuid(tag: u128) -> Uuid {
        Uuid::from_u128(0x000C_0F16_0000_0000_0000_0000_0000_0000 | tag)
    }

    #[test]
    fn hold_then_complete_releases() {
        let uuid = unique_uuid(1);
        let (_rx, _notify) = open_session(uuid);
        assert!(!is_held(uuid));
        hold(uuid).unwrap();
        assert!(is_held(uuid));
        complete(uuid).unwrap();
        assert!(!is_held(uuid));
        close_session(uuid);
    }

    #[test]
    fn complete_without_hold_is_rejected() {
        let uuid = unique_uuid(2);
        let (_rx, _notify) = open_session(uuid);
        assert_eq!(complete(uuid).unwrap_err(), "no matching config-phase hold");
        close_session(uuid);
    }

    #[test]
    fn unknown_uuid_is_rejected() {
        let uuid = unique_uuid(3);
        assert!(hold(uuid).is_err());
        assert!(complete(uuid).is_err());
        assert!(send_custom_payload(uuid, "plugin:sync".into(), vec![1]).is_err());
    }

    #[test]
    fn send_payload_queues() {
        let uuid = unique_uuid(4);
        let (mut rx, _notify) = open_session(uuid);
        send_custom_payload(uuid, "plugin:sync".into(), vec![1, 2, 3]).unwrap();
        let outgoing = rx.try_recv().expect("queued");
        assert_eq!(outgoing.channel, "plugin:sync");
        assert_eq!(outgoing.data, vec![1, 2, 3]);
        close_session(uuid);
    }

    #[test]
    fn channel_must_be_namespaced() {
        let uuid = unique_uuid(5);
        let (_rx, _notify) = open_session(uuid);
        assert!(send_custom_payload(uuid, "sync".into(), vec![]).is_err());
        close_session(uuid);
    }

    #[test]
    fn payload_too_large_is_rejected() {
        let uuid = unique_uuid(6);
        let (_rx, _notify) = open_session(uuid);
        let data = vec![0; MAX_PAYLOAD + 1];
        assert_eq!(
            send_custom_payload(uuid, "plugin:sync".into(), data).unwrap_err(),
            "config-phase payload exceeds 1 MiB"
        );
        close_session(uuid);
    }

    #[test]
    fn two_holds_need_two_completes() {
        let uuid = unique_uuid(7);
        let (_rx, _notify) = open_session(uuid);
        hold(uuid).unwrap();
        hold(uuid).unwrap();
        complete(uuid).unwrap();
        assert!(is_held(uuid));
        complete(uuid).unwrap();
        assert!(!is_held(uuid));
        close_session(uuid);
    }
}
