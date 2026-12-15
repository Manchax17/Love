use std::time::Duration;

use axum::{
    Router,
    extract::{
        State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::HeaderMap,
    response::Response,
    routing::get,
};
use tokio::sync::broadcast;
use utoipa::OpenApi;
use uuid::Uuid;

use super::auth::{credentials::bearer_hash, service::auth_with_hash};
use crate::{AppState, error::ApiError};

#[derive(Clone)]
pub(crate) struct Events(broadcast::Sender<Event>);

impl Events {
    pub fn new() -> Self {
        Self(broadcast::channel(64).0)
    }
    pub fn publish(&self, event: Event) {
        let _ = self.0.send(event);
    }
}

#[derive(Clone, Copy)]
enum Audience {
    Couple(Uuid),
    User(Uuid),
}

#[derive(Clone, Copy)]
pub(crate) struct Event {
    audience: Audience,
    resource: &'static str,
}

impl Event {
    pub fn for_couple(couple: Uuid, resource: &'static str) -> Self {
        Self {
            audience: Audience::Couple(couple),
            resource,
        }
    }
    pub fn for_user(user: Uuid, resource: &'static str) -> Self {
        Self {
            audience: Audience::User(user),
            resource,
        }
    }
}

#[derive(OpenApi)]
#[openapi(paths(upgrade))]
pub(crate) struct Doc;

pub(crate) fn router() -> Router<AppState> {
    Router::new().route("/v1/events", get(upgrade))
}

#[utoipa::path(get, path = "/v1/events", security(("bearer" = [])), responses((status = 101, description = "Authenticated invalidation stream"), (status = 401)))]
async fn upgrade(
    State(state): State<AppState>,
    headers: HeaderMap,
    upgrade: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    let hash = bearer_hash(&headers)?;
    let user = auth_with_hash(&state.pool, &hash).await?;
    let events = state.events.0.subscribe();
    Ok(upgrade
        .max_message_size(1024)
        .max_frame_size(1024)
        .on_upgrade(move |socket| live(socket, state, events, user, hash)))
}

async fn live(
    mut socket: WebSocket,
    state: AppState,
    mut events: broadcast::Receiver<Event>,
    user: Uuid,
    hash: Vec<u8>,
) {
    if invalidation(&mut socket, "all").await.is_err() {
        return;
    }
    let mut heartbeat = tokio::time::interval(Duration::from_secs(15));
    loop {
        tokio::select! {
            result = socket.recv() => match result {
                Some(Ok(Message::Pong(_) | Message::Ping(_))) => {},
                _ => break,
            },
            _ = heartbeat.tick() => {
                if auth_with_hash(&state.pool, &hash).await.is_err() || socket.send(Message::Ping(Vec::new().into())).await.is_err() { break; }
            },
            event = events.recv() => {
                let Some(event) = event_or_resync(event, user) else { break; };
                if auth_with_hash(&state.pool, &hash).await.is_err() { break; }
                let allowed = match event.audience {
                    Audience::User(target) => target == user,
                    Audience::Couple(couple) => sqlx::query_scalar::<_, bool>(
                        "SELECT EXISTS(SELECT 1 FROM couple_members WHERE couple_id = $1 AND user_id = $2)",
                    ).bind(couple).bind(user).fetch_one(&state.pool).await.unwrap_or(false),
                };
                if allowed && invalidation(&mut socket, event.resource).await.is_err() { break; }
            },
        }
    }
    let _ = socket.send(Message::Close(None)).await;
}

async fn invalidation(socket: &mut WebSocket, resource: &str) -> Result<(), axum::Error> {
    socket
        .send(Message::Text(
            format!(r#"{{"type":"invalidate","resource":"{resource}"}}"#).into(),
        ))
        .await
}

/// A closed channel ends the stream; a lagging subscriber falls back to a full
/// resynchronization of its own resources.
fn event_or_resync(
    result: Result<Event, broadcast::error::RecvError>,
    user: Uuid,
) -> Option<Event> {
    match result {
        Ok(event) => Some(event),
        Err(broadcast::error::RecvError::Closed) => None,
        Err(broadcast::error::RecvError::Lagged(_)) => Some(Event::for_user(user, "all")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lagging_subscriber_must_perform_a_full_resync() {
        let events = Events::new();
        let mut receiver = events.0.subscribe();
        for _ in 0..65 {
            events.publish(Event::for_user(Uuid::new_v4(), "location"));
        }
        assert!(matches!(
            receiver.try_recv(),
            Err(broadcast::error::TryRecvError::Lagged(_))
        ));

        let user = Uuid::new_v4();
        let resync = event_or_resync(Err(broadcast::error::RecvError::Lagged(65)), user)
            .expect("a lagging subscriber resynchronizes");
        assert!(matches!(resync.audience, Audience::User(target) if target == user));
        assert_eq!(resync.resource, "all");
        assert!(
            event_or_resync(Err(broadcast::error::RecvError::Closed), user).is_none(),
            "a closed channel ends the stream instead of resynchronizing"
        );
    }
}
