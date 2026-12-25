//! Accepts connections and speaks HTTP/1.1 on them, within limits on their number, age and slowness. `axum::serve` has none.

use std::io;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::Router;
use axum::extract::Request;
use hyper::server::conn::http1;
use hyper::service::{Service, service_fn};
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::service::TowerToHyperService;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use tokio::time::{Instant, timeout, timeout_at};

/// Connections at once; more wait to be accepted.
const CONNECTIONS: usize = 1024;
/// How old a connection gets, unless a request on it needs longer. Its owner may just open another; one that reads no answers ends here.
const AGE: Duration = Duration::from_secs(5 * 60);
/// Bytes of a request's head at most.
const HEAD: usize = 16 * 1024;

/// The connection a request came on.
#[derive(Clone)]
pub struct Peer {
    /// The address at its other end.
    pub ip: IpAddr,
    /// When it ends.
    ends: Arc<Mutex<Instant>>,
}

impl Peer {
    /// Lets the connection live for at least `time` from now on: a large body takes longer than [`AGE`].
    pub fn stay(&self, time: Duration) {
        let mut ends = self.ends.lock().unwrap_or_else(PoisonError::into_inner);
        *ends = (*ends).max(Instant::now() + time);
    }

    fn ends(&self) -> Instant {
        *self.ends.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Serves `app` on `listener`. A request's head has `patience` to arrive, and so has the next one on an idle connection.
pub async fn serve(listener: TcpListener, app: Router, patience: Duration) -> io::Result<()> {
    let app = TowerToHyperService::new(app);
    let seats = Arc::new(Semaphore::new(CONNECTIONS));
    loop {
        let seat = seats.clone().acquire_owned().await.map_err(io::Error::other)?;
        match listener.accept().await {
            Ok((stream, peer)) => {
                let peer = Peer {
                    ip: peer.ip(),
                    ends: Arc::new(Mutex::new(Instant::now() + AGE)),
                };
                let connection = connection(stream, peer, app.clone(), patience);
                tokio::spawn(async move {
                    connection.await;
                    drop(seat);
                });
            }
            // Out of sockets, or the other end is gone already: neither is a reason to stop.
            Err(e) => {
                eprintln!("civbb-hub: accepting a connection: {e}");
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    }
}

async fn connection(stream: TcpStream, peer: Peer, app: TowerToHyperService<Router>, patience: Duration) {
    let of_requests = peer.clone();
    let service = service_fn(move |mut request: Request<_>| {
        request.extensions_mut().insert(of_requests.clone());
        app.call(request)
    });
    let connection = http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(patience)
        .max_buf_size(HEAD)
        .serve_connection(TokioIo::new(stream), service);
    let mut connection = std::pin::pin!(connection);
    // How a connection ended is its client's business; what went wrong on our side is logged where it happens.
    let mut end = peer.ends();
    while timeout_at(end, connection.as_mut()).await.is_err() {
        let later = peer.ends();
        if later <= end {
            connection.as_mut().graceful_shutdown();
            let _ = timeout(patience, connection).await;
            return;
        }
        end = later;
    }
}
