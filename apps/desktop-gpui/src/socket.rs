//! A WebSocket on top of `reqwest`, so it uses the same TLS and proxy settings
//! as every other request.

use crate::api::on_runtime;
use anyhow::{Result, bail};
use base64::{Engine as _, prelude::BASE64_STANDARD};
use futures::{SinkExt as _, StreamExt as _};
use reqwest::{Client, StatusCode, Upgraded, header};
use std::{sync::LazyLock, time::Duration};
use tokio::{
    sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel},
    time::{Instant, timeout, timeout_at},
};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{Message, protocol::Role},
};

const OPEN_WITHIN: Duration = Duration::from_secs(20);
/// The server pings every 15 seconds. After this long the connection is dead.
const SILENCE: Duration = Duration::from_secs(45);

/// Without the time limit of the other requests, and never over HTTP/2, which
/// has no upgrade.
static CLIENT: LazyLock<Client> = LazyLock::new(|| {
    Client::builder()
        .http1_only()
        .build()
        .expect("WebSocket client")
});

pub struct Socket {
    /// Dropping this closes the connection.
    pub outgoing: UnboundedSender<String>,
    pub incoming: async_channel::Receiver<Incoming>,
}

pub enum Incoming {
    Text(String),
    /// Always the last one. The code is there when the server gave a reason.
    Closed(Option<u16>),
}

/// Opens a WebSocket at an `http` or `https` address.
pub async fn open(url: String) -> Result<Socket> {
    on_runtime(async move {
        let key = BASE64_STANDARD.encode(uuid::Uuid::new_v4().as_bytes());
        let request = CLIENT
            .get(url)
            .header(header::CONNECTION, "Upgrade")
            .header(header::UPGRADE, "websocket")
            .header(header::SEC_WEBSOCKET_VERSION, "13")
            .header(header::SEC_WEBSOCKET_KEY, key);
        let connection = timeout(OPEN_WITHIN, async {
            let response = request.send().await?;
            if response.status() != StatusCode::SWITCHING_PROTOCOLS {
                bail!("the server did not open a WebSocket");
            }
            Ok(response.upgrade().await?)
        })
        .await??;
        let stream = WebSocketStream::from_raw_socket(connection, Role::Client, None).await;
        let (outgoing, to_send) = unbounded_channel();
        let (received, incoming) = async_channel::unbounded();
        tokio::spawn(async move {
            let code = run(stream, to_send, &received).await;
            let _ = received.send(Incoming::Closed(code)).await;
        });
        Ok(Socket { outgoing, incoming })
    })
    .await
}

/// Passes messages on until one side closes. Returns the server's reason.
async fn run(
    mut stream: WebSocketStream<Upgraded>,
    mut to_send: UnboundedReceiver<String>,
    received: &async_channel::Sender<Incoming>,
) -> Option<u16> {
    let mut heard_at = Instant::now();
    loop {
        tokio::select! {
            text = to_send.recv() => match text {
                Some(text) => stream.send(Message::text(text)).await.ok()?,
                None => {
                    let _ = stream.close(None).await;
                    return None;
                }
            },
            message = timeout_at(heard_at + SILENCE, stream.next()) => {
                heard_at = Instant::now();
                match message.ok()??.ok()? {
                    Message::Text(text) => {
                        received.send(Incoming::Text(text.to_string())).await.ok()?
                    }
                    Message::Close(frame) => return frame.map(|frame| frame.code.into()),
                    // Reading also answers pings.
                    _ => {}
                }
            }
        }
    }
}
