//! Real-time endpoint, compatible with the `y-websocket` client.

use crate::{
    App,
    limit::Bucket,
    room::{Room, RoomError},
    users::Token,
};
use axum::{
    body::Bytes,
    extract::ws::{CloseFrame, Message as Frame, WebSocket},
};
use std::{
    collections::HashMap,
    sync::{Arc, atomic::{AtomicU64, Ordering}},
    time::{Duration, Instant},
};
use tokio::{sync::OwnedSemaphorePermit, sync::broadcast::error::RecvError, time};
use yrs::{
    encoding::read::Cursor,
    sync::{AwarenessUpdate, Message, MessageReader},
    updates::{decoder::DecoderV1, encoder::Encode},
};

/// `y-websocket` reconnects after 30 s without a message, so stay well below.
const HEARTBEAT: Duration = Duration::from_secs(12);
const IDLE_TIMEOUT: Duration = Duration::from_secs(60);
const SEND_TIMEOUT: Duration = Duration::from_secs(10);
const MSG_BURST: f64 = 500.0;
const MSG_PER_SEC: f64 = 100.0;

const TRY_AGAIN: u16 = 1013;
const BAD_DATA: u16 = 1007;
const TOO_LARGE: u16 = 1009;

/// Cleans up even if the connection task panics.
struct Leave(Arc<Room>, u64);

impl Drop for Leave {
    fn drop(&mut self) {
        self.0.leave(self.1);
    }
}

pub async fn run(
    app: Arc<App>,
    room: Arc<Room>,
    token: Token,
    mut socket: WebSocket,
    _permit: OwnedSemaphorePermit,
) {
    let code = session(&app, &room, &token, &mut socket).await;
    if let Some(code) = code {
        let frame = Frame::Close(Some(CloseFrame { code, reason: "".into() }));
        let _ = time::timeout(SEND_TIMEOUT, socket.send(frame)).await;
    }
}

/// Returns the close code to send, or `None` if the peer is already gone.
async fn session(
    app: &App,
    room: &Arc<Room>,
    token: &Token,
    socket: &mut WebSocket,
) -> Option<u16> {
    static NEXT_ID: AtomicU64 = AtomicU64::new(1);
    let conn = NEXT_ID.fetch_add(1, Ordering::Relaxed);

    let Ok((mut updates, hello)) = room.join() else { return Some(TRY_AGAIN) };
    let _leave = Leave(room.clone(), conn);
    for bytes in hello {
        send(socket, Frame::Binary(bytes)).await?;
    }

    let keepalive: Bytes =
        Message::Awareness(AwarenessUpdate { clients: HashMap::new() }).encode_v1().into();
    let mut heartbeat = time::interval(HEARTBEAT);
    let mut last_seen = Instant::now();
    let mut bucket = Bucket::full(MSG_BURST);
    let mut stopping = app.stopping.subscribe();

    loop {
        tokio::select! {
            frame = socket.recv() => {
                let frame = frame?.ok()?;
                last_seen = Instant::now();
                // Slow down floods instead of dropping edits.
                if let Err(wait) = bucket.take(MSG_BURST, MSG_PER_SEC) {
                    time::sleep(wait).await;
                }
                let bytes = match frame {
                    Frame::Binary(bytes) => bytes,
                    Frame::Close(_) => return None,
                    Frame::Text(_) => return Some(BAD_DATA),
                    Frame::Ping(_) | Frame::Pong(_) => continue,
                };
                match handle(app, room, conn, token, &bytes) {
                    Ok(replies) => for reply in replies {
                        send(socket, Frame::Binary(reply)).await?;
                    },
                    Err(RoomError::TooLarge) => return Some(TOO_LARGE),
                    Err(RoomError::Broken) => return Some(TRY_AGAIN),
                    Err(RoomError::BadUpdate | RoomError::Conflict) => return Some(BAD_DATA),
                }
            }
            update = updates.recv() => match update {
                Ok(update) if update.from == Some(conn) => {}
                Ok(update) => send(socket, Frame::Binary(update.bytes)).await?,
                // Too slow, some updates are lost: reconnecting resyncs everything.
                Err(RecvError::Lagged(_) | RecvError::Closed) => return Some(TRY_AGAIN),
            },
            _ = heartbeat.tick() => {
                if last_seen.elapsed() > IDLE_TIMEOUT || room.is_broken() {
                    return Some(TRY_AGAIN);
                }
                send(socket, Frame::Ping(Bytes::new())).await?;
                send(socket, Frame::Binary(keepalive.clone())).await?;
            }
            // The block drops the returned guard, which is not `Send`.
            _ = async { let _ = stopping.wait_for(|stop| *stop).await; } => return Some(TRY_AGAIN),
        }
    }
}

fn handle(
    app: &App,
    room: &Room,
    conn: u64,
    token: &Token,
    bytes: &[u8],
) -> Result<Vec<Bytes>, RoomError> {
    let mut decoder = DecoderV1::new(Cursor::new(bytes));
    let mut replies = Vec::new();
    for msg in MessageReader::new(&mut decoder) {
        let msg = msg.map_err(|_| RoomError::BadUpdate)?;
        replies.extend(room.handle(conn, &app.users.get(token), msg)?);
    }
    Ok(replies)
}

async fn send(socket: &mut WebSocket, frame: Frame) -> Option<()> {
    time::timeout(SEND_TIMEOUT, socket.send(frame)).await.ok()?.ok()
}
