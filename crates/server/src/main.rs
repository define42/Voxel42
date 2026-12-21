//! Serve the browser client and one shared world on the same origin.
mod room;

use axum::{
    Router,
    extract::{
        Request, State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::{HeaderMap, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Redirect, Response},
    routing::get,
};
use axum_server::tls_rustls::RustlsConfig;
use room::{Action, MAX_PLAYERS, Room, Session};
use serde_json::json;
use std::{
    env,
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::Semaphore,
    time::{Instant, interval, timeout},
};
use tower_http::services::ServeDir;

#[derive(Clone)]
struct Server {
    room: Arc<Mutex<Room>>,
    capacity: Arc<Semaphore>,
}

impl Server {
    // SQLite and terrain generation are blocking. No network I/O holds this lock.
    async fn with_room<T: Send + 'static>(
        &self,
        f: impl FnOnce(&mut Room) -> T + Send + 'static,
    ) -> T {
        let room = Arc::clone(&self.room);
        tokio::task::spawn_blocking(move || f(&mut room.lock().unwrap()))
            .await
            .unwrap()
    }
}

async fn upgrade(
    State(server): State<Server>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    if let Some(origin) = headers.get(header::ORIGIN) {
        let origin = origin.to_str().unwrap_or_default();
        let host = headers.get(header::HOST).and_then(|h| h.to_str().ok());
        if host.is_none()
            || (origin.strip_prefix("https://") != host && origin.strip_prefix("http://") != host)
        {
            return StatusCode::FORBIDDEN.into_response();
        }
    }
    let Ok(permit) = server.capacity.clone().try_acquire_owned() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    ws.max_frame_size(1024)
        .max_message_size(1024)
        .on_upgrade(move |mut socket| async move {
            let _permit = permit;
            match server.with_room(Room::join).await {
                Ok(session) => {
                    let id = session.id;
                    play(&server, &mut socket, session).await;
                    server.with_room(move |room| room.leave(id)).await;
                }
                Err(error) => eprintln!("Cannot open the shared world: {error}"),
            }
        })
}

async fn send(socket: &mut WebSocket, message: Message) -> bool {
    matches!(
        timeout(Duration::from_secs(10), socket.send(message)).await,
        Ok(Ok(()))
    )
}

async fn play(server: &Server, socket: &mut WebSocket, session: Session) {
    let Session {
        id,
        welcome,
        mut events,
    } = session;
    if !send(socket, Message::Text(welcome)).await {
        return;
    }
    let mut heartbeat = interval(Duration::from_secs(15));
    let mut last_input = Instant::now();
    let mut window = last_input;
    let mut frames = 0;
    loop {
        let output = tokio::select! {
            event = events.recv() => {
                // A lagging client must rejoin for a new snapshot, never skip edits.
                let Ok((skip, data)) = event else { break };
                if skip == Some(id) { continue; }
                Message::Text(data)
            }
            _ = heartbeat.tick() => {
                if last_input.elapsed() > Duration::from_secs(45) { break; }
                Message::Ping(Default::default())
            }
            message = socket.recv() => {
                last_input = Instant::now();
                if window.elapsed() >= Duration::from_secs(1) {
                    frames = 0;
                    window = last_input;
                }
                frames += 1;
                if frames > 60 { break; }
                let text = match message {
                    Some(Ok(Message::Text(text))) => text,
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                    Some(Ok(Message::Close(_))) => {
                        // Drive the stream once more to flush its automatic close reply.
                        let _ = timeout(Duration::from_secs(2), socket.recv()).await;
                        break;
                    }
                    _ => break,
                };
                let result = match serde_json::from_str::<Action>(&text) {
                    Ok(action) => server.with_room(move |room| room.apply(id, action)).await,
                    Err(_) => Err("Invalid message"),
                };
                match result {
                    Ok(()) => continue,
                    Err(message) => Message::Text(json!({"type":"error","message":message}).to_string().into()),
                }
            }
        };
        if !send(socket, output).await {
            break;
        }
    }
}

async fn multiplayer_default(request: Request, next: Next) -> Response {
    if request.uri().path() == "/" && request.uri().query().is_none() {
        return Redirect::temporary("/?multiplayer").into_response();
    }
    next.run(request).await
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let addr: SocketAddr = env::var("VOXEL42_ADDR")
        .unwrap_or_else(|_| "127.0.0.1:8080".into())
        .parse()?;
    let web = env::var("VOXEL42_WEB").unwrap_or_else(|_| "web".into());
    let path = env::var("VOXEL42_DB").unwrap_or_else(|_| "voxel42-v2.sqlite3".into());
    let seed = env::var("VOXEL42_SEED")
        .unwrap_or_else(|_| "42".into())
        .parse()?;
    let tls = match (env::var_os("VOXEL42_CERT"), env::var_os("VOXEL42_KEY")) {
        (None, None) => None,
        (Some(cert), Some(key)) => Some(RustlsConfig::from_pem_file(cert, key).await?),
        _ => return Err("Supply both VOXEL42_CERT and VOXEL42_KEY to enable TLS".into()),
    };
    let server = Server {
        room: Arc::new(Mutex::new(Room::open(&path, seed)?)),
        capacity: Arc::new(Semaphore::new(MAX_PLAYERS)),
    };
    let app = Router::new()
        .route("/ws", get(upgrade))
        .fallback_service(ServeDir::new(web))
        .layer(middleware::from_fn(multiplayer_default))
        .with_state(server)
        .into_make_service();

    // Container runtimes signal PID 1 with SIGTERM. Stop accepting requests
    // and let any in-flight database writes complete before the process exits.
    let handle = axum_server::Handle::new();
    let shutdown = handle.clone();
    #[cfg(unix)]
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    tokio::spawn(async move {
        #[cfg(unix)]
        tokio::select! {
            _ = term.recv() => {},
            _ = tokio::signal::ctrl_c() => {},
        }
        #[cfg(not(unix))]
        let _ = tokio::signal::ctrl_c().await;
        shutdown.graceful_shutdown(Some(Duration::from_secs(2)));
    });

    if let Some(config) = tls {
        println!("Voxel42 https://{addr}/  SQLite {path}");
        axum_server::bind_rustls(addr, config)
            .handle(handle)
            .serve(app)
            .await?;
    } else {
        println!("Voxel42 http://{addr}/  SQLite {path}");
        axum_server::bind(addr).handle(handle).serve(app).await?;
    }
    Ok(())
}
