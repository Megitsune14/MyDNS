use axum::{
    extract::{
        Query, State, WebSocketUpgrade,
        ws::{CloseFrame, Message, WebSocket},
    },
    response::Response,
};
use serde::Deserialize;
use tokio::{
    sync::{OwnedSemaphorePermit, broadcast::error::RecvError},
    time::{Duration, timeout},
};

use super::{ApiError, ApiState};

const UNAUTHORIZED: u16 = 4401;
const SEND_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_CLIENT_MESSAGE: usize = 1024;

#[derive(Deserialize)]
pub struct LiveParams {
    token: Option<String>,
}

pub async fn live(
    State(state): State<ApiState>,
    Query(params): Query<LiveParams>,
    upgrade: WebSocketUpgrade,
) -> Result<Response, ApiError> {
    let slots = state.live_clients.clone();
    let permit = slots
        .try_acquire_owned()
        .map_err(|_| ApiError::Unavailable("Trop de connexions"))?;
    let token = params.token.unwrap_or_default();
    let authorized = state.tokens.username(&token).is_some();
    Ok(upgrade
        .max_message_size(MAX_CLIENT_MESSAGE)
        .on_upgrade(move |socket| async move {
            if authorized {
                stream(socket, state, permit).await;
            } else {
                reject(socket).await;
            }
        }))
}

async fn reject(mut socket: WebSocket) {
    let frame = CloseFrame {
        code: UNAUTHORIZED,
        reason: "Non autorisé".into(),
    };
    let close = socket.send(Message::Close(Some(frame)));
    let _ = timeout(SEND_TIMEOUT, close).await;
}

async fn stream(mut socket: WebSocket, state: ApiState, _permit: OwnedSemaphorePermit) {
    let mut events = state.live.subscribe();
    loop {
        tokio::select! {
            event = events.recv() => match event {
                Ok(text) => {
                    let sent = timeout(SEND_TIMEOUT, socket.send(Message::Text(text))).await;
                    if !matches!(sent, Ok(Ok(()))) {
                        return;
                    }
                }
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            },
            message = socket.recv() => {
                if !matches!(message, Some(Ok(_))) {
                    return;
                }
            }
        }
    }
}
