//! Accepts connections and speaks HTTP/1.1 on them, within limits on their number, age and slowness. `axum::serve` has none.

use std::io;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::Request;
use hyper::server::conn::http1;
use hyper::service::{Service, service_fn};
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::service::TowerToHyperService;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;

/// Connections at once; more wait to be accepted.
const CONNECTIONS: usize = 1024;
/// How old a connection gets. Its owner may just open another; one that reads no answers ends here.
const AGE: Duration = Duration::from_secs(5 * 60);
/// Bytes of a request's head at most.
const HEAD: usize = 16 * 1024;

/// The address at the other end of the connection a request came on.
#[derive(Clone, Copy)]
pub struct Peer(pub IpAddr);

/// Serves `app` on `listener`. A request's head has `patience` to arrive, and so has the next one on an idle connection.
pub async fn serve(listener: TcpListener, app: Router, patience: Duration) -> io::Result<()> {
    let app = TowerToHyperService::new(app);
    let seats = Arc::new(Semaphore::new(CONNECTIONS));
    loop {
        let seat = seats.clone().acquire_owned().await.map_err(io::Error::other)?;
        match listener.accept().await {
            Ok((stream, peer)) => {
                let connection = connection(stream, Peer(peer.ip()), app.clone(), patience);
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
    let service = service_fn(move |mut request: Request<_>| {
        request.extensions_mut().insert(peer);
        app.call(request)
    });
    let connection = http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(patience)
        .max_buf_size(HEAD)
        .serve_connection(TokioIo::new(stream), service);
    let mut connection = std::pin::pin!(connection);
    // How a connection ended is its client's business; what went wrong on our side is logged where it happens.
    if tokio::time::timeout(AGE, connection.as_mut()).await.is_err() {
        connection.as_mut().graceful_shutdown();
        let _ = tokio::time::timeout(patience, connection).await;
    }
}
