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
use room::{Action, Room, Session, wire};
use std::{
    env,
    net::SocketAddr,
    sync::{Arc, mpsc},
    thread,
    time::Duration,
};
use tokio::{
    sync::{Semaphore, oneshot},
    time::{Instant, interval, timeout},
};
use tower_http::services::ServeDir;

const TICK: Duration = Duration::from_millis(50);

enum Command {
    Join(wire::Hello, oneshot::Sender<Session>),
    Input(u32, Action, oneshot::Sender<()>),
    Leave(u32),
    Stop,
}

// One owner orders snapshots, database commits and movement. A socket waits
// for its command before submitting another. Slow network writes are separate.
fn run_room(mut room: Room, rx: mpsc::Receiver<Command>) {
    let mut growth_clock = Instant::now();
    let mut next = growth_clock + TICK;
    loop {
        if Instant::now() >= next {
            // Advance in whole seconds, retaining the fractional remainder.
            // Plant growth continues between visits while the server is up.
            let elapsed = growth_clock.elapsed().as_secs();
            if elapsed != 0 {
                growth_clock += Duration::from_secs(elapsed);
                if let Err(error) = room.advance_growth(elapsed) {
                    eprintln!("Cannot save plant growth: {error}");
                }
            }
            room.flush();
            next += TICK;
            if next <= Instant::now() {
                next = Instant::now() + TICK;
            }
        }
        match rx.recv_timeout(next.saturating_duration_since(Instant::now())) {
            Ok(Command::Join(hello, reply)) => {
                if let Err(session) = reply.send(room.join(hello)) {
                    room.leave(session.id);
                }
            }
            Ok(Command::Input(id, action, done)) => {
                room.handle(id, action);
                let _ = done.send(());
            }
            Ok(Command::Leave(id)) => room.leave(id),
            Ok(Command::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
            Err(mpsc::RecvTimeoutError::Timeout) => (),
        }
    }
}

#[derive(Clone)]
struct Server {
    room: mpsc::Sender<Command>,
    capacity: Arc<Semaphore>,
}

fn player_limit(value: Option<&str>) -> Result<usize, &'static str> {
    value
        .unwrap_or("1024")
        .parse::<std::num::NonZeroU16>()
        .map(|n| usize::from(n.get()))
        .map_err(|_| "VOXEL42_MAX_PLAYERS must be an integer from 1 to 65535")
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
            let Ok(Some(Ok(Message::Binary(bytes)))) =
                timeout(Duration::from_secs(10), socket.recv()).await
            else {
                return;
            };
            let Some(hello) = wire::hello(&bytes) else {
                return;
            };
            let (reply, result) = oneshot::channel();
            if server.room.send(Command::Join(hello, reply)).is_err() {
                return;
            }
            if let Ok(session) = result.await {
                let id = session.id;
                play(&server, &mut socket, session).await;
                let _ = server.room.send(Command::Leave(id));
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
    if !send(socket, Message::Binary(welcome.into())).await {
        return;
    }
    let mut heartbeat = interval(Duration::from_secs(15));
    let mut last_input = Instant::now();
    let mut window = last_input;
    let mut frames = 0;
    loop {
        let output = tokio::select! {
            event = events.recv() => {
                let Some(data) = event else { break };
                Message::Binary(data.into())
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
                let bytes = match message {
                    Some(Ok(Message::Binary(bytes))) => bytes,
                    Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                    Some(Ok(Message::Close(_))) => {
                        // Drive the stream once more to flush its automatic close reply.
                        let _ = timeout(Duration::from_secs(2), socket.recv()).await;
                        break;
                    }
                    _ => break,
                };
                let Some(action) = wire::action(&bytes) else { break };
                let (done, result) = oneshot::channel();
                if server.room.send(Command::Input(id, action, done)).is_err()
                    || result.await.is_err() { break; }
                continue;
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
    let path = env::var("VOXEL42_DB").unwrap_or_else(|_| "voxel42-v4.sqlite3".into());
    let seed = env::var("VOXEL42_SEED")
        .unwrap_or_else(|_| "42".into())
        .parse()?;
    let tls = match (env::var_os("VOXEL42_CERT"), env::var_os("VOXEL42_KEY")) {
        (None, None) => None,
        (Some(cert), Some(key)) => Some(RustlsConfig::from_pem_file(cert, key).await?),
        _ => return Err("Supply both VOXEL42_CERT and VOXEL42_KEY to enable TLS".into()),
    };
    let limit = player_limit(env::var("VOXEL42_MAX_PLAYERS").ok().as_deref())?;
    let room = Room::open(&path, seed)?;
    let (commands, rx) = mpsc::channel();
    let worker = thread::Builder::new()
        .name("world".into())
        .spawn(move || run_room(room, rx))?;
    let server = Server {
        room: commands.clone(),
        capacity: Arc::new(Semaphore::new(limit)),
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

    let result = if let Some(config) = tls {
        println!("Voxel42 https://{addr}/  SQLite {path}  Players {limit}");
        axum_server::bind_rustls(addr, config)
            .handle(handle)
            .serve(app)
            .await
    } else {
        println!("Voxel42 http://{addr}/  SQLite {path}  Players {limit}");
        axum_server::bind(addr).handle(handle).serve(app).await
    };
    // Finish commands already queued, then close SQLite before exiting.
    let _ = commands.send(Command::Stop);
    worker.join().map_err(|_| "world worker failed")?;
    result?;
    Ok(())
}

#[test]
fn capacity_defaults_and_limits() {
    assert_eq!(player_limit(None), Ok(1024));
    for n in [1, 32, 64, 128, 256, 1024, 65535] {
        assert_eq!(player_limit(Some(&n.to_string())), Ok(n));
    }
    for value in ["", "0", "65536", "-2", "ten", "0.5"] {
        assert!(player_limit(Some(value)).is_err());
    }
}
