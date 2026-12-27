//! Every way a request can fail, with the status and the code the client gets.

use axum::Json;
use axum::http::header::RETRY_AFTER;
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use serde_json::json;

/// Why a request was not done. `openapi.json` lists the codes.
#[derive(Debug)]
pub enum Error {
    /// The body is not the JSON that the route takes.
    Body,
    /// The body is larger than the route takes.
    TooLarge,
    /// The request took too long to arrive or to answer.
    Slow,
    /// Too many requests; the next one has a chance after this many seconds.
    Rate(u64),
    /// There is no such route.
    Route,
    /// The route does not take this method.
    Method,
    /// No session, or one that has ended.
    Session,
    /// The challenge is not from this hub, too old, or used.
    Challenge,
    /// The signature does not fit the key and what was to be signed.
    Signature,
    /// The key signed correctly but belongs to no account.
    UnknownDevice,
    /// The invite code does not exist, is used, or has expired.
    Invite,
    /// The code leads to no instance, has let in as many as it may, or has expired.
    Link,
    /// The instance keeps the caller out for good.
    Banned,
    /// The caller was kicked out of it; there is a way back after this many seconds.
    Kicked(u64),
    /// It lets in only its owner and moderators now.
    Locked,
    /// The other one owns the instance, or moderates it as the caller does.
    Protected,
    /// The caller has blocked the other one.
    Blocked,
    /// No device that shows this code asks for the account, or its time is over.
    DeviceCode,
    /// The account's only device: without it nobody could sign in.
    LastDevice,
    /// The name is not 3 to 20 ASCII letters, digits and underscores.
    Name,
    /// Another account has the name, or had it until lately.
    NameTaken,
    /// The key belongs to an account already.
    DeviceTaken,
    /// No such account, or nothing between it and the caller.
    NotFound,
    /// Nobody is their own friend, or has themselves removed.
    Yourself,
    /// One of the two accounts has as many friends or open questions, or the caller as many codes, devices, instances, links or
    /// moderators, as allowed.
    TooMany,
    /// The account's packages would be more, or larger together, than allowed.
    Full,
    /// The package did not pass the checks; its owner is told why.
    Package(String),
    /// The node has no room for another instance.
    NodeFull,
    /// The node does not answer, or there is none.
    NodeUnreachable,
    /// The hub's fault; the text is for its log only.
    Internal(String),
}

impl Error {
    fn parts(&self) -> (StatusCode, &'static str) {
        match self {
            Error::Body => (StatusCode::BAD_REQUEST, "body"),
            Error::TooLarge => (StatusCode::PAYLOAD_TOO_LARGE, "too_large"),
            Error::Slow => (StatusCode::REQUEST_TIMEOUT, "slow"),
            Error::Rate(_) => (StatusCode::TOO_MANY_REQUESTS, "rate"),
            Error::Route => (StatusCode::NOT_FOUND, "route"),
            Error::Method => (StatusCode::METHOD_NOT_ALLOWED, "method"),
            Error::Session => (StatusCode::UNAUTHORIZED, "session"),
            Error::Challenge => (StatusCode::UNAUTHORIZED, "challenge"),
            Error::Signature => (StatusCode::UNAUTHORIZED, "signature"),
            Error::UnknownDevice => (StatusCode::FORBIDDEN, "unknown_device"),
            Error::Invite => (StatusCode::FORBIDDEN, "invite"),
            Error::Link => (StatusCode::FORBIDDEN, "link"),
            Error::Banned => (StatusCode::FORBIDDEN, "banned"),
            Error::Kicked(_) => (StatusCode::FORBIDDEN, "kicked"),
            Error::Locked => (StatusCode::FORBIDDEN, "locked"),
            Error::Protected => (StatusCode::FORBIDDEN, "protected"),
            Error::Blocked => (StatusCode::CONFLICT, "blocked"),
            Error::DeviceCode => (StatusCode::FORBIDDEN, "device_code"),
            Error::LastDevice => (StatusCode::CONFLICT, "last_device"),
            Error::Name => (StatusCode::BAD_REQUEST, "name"),
            Error::NameTaken => (StatusCode::CONFLICT, "name_taken"),
            Error::DeviceTaken => (StatusCode::CONFLICT, "device_taken"),
            Error::NotFound => (StatusCode::NOT_FOUND, "not_found"),
            Error::Yourself => (StatusCode::BAD_REQUEST, "yourself"),
            Error::TooMany => (StatusCode::CONFLICT, "too_many"),
            Error::Full => (StatusCode::CONFLICT, "full"),
            Error::Package(_) => (StatusCode::UNPROCESSABLE_ENTITY, "package"),
            Error::NodeFull => (StatusCode::SERVICE_UNAVAILABLE, "node_full"),
            Error::NodeUnreachable => (StatusCode::BAD_GATEWAY, "node_unreachable"),
            Error::Internal(_) => (StatusCode::INTERNAL_SERVER_ERROR, "internal"),
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Internal(why) => f.write_str(why),
            other => f.write_str(other.parts().1),
        }
    }
}

impl std::error::Error for Error {}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        if let Error::Internal(why) = &self {
            eprintln!("civbb-hub: {why}");
        }
        let (status, code) = self.parts();
        let mut body = json!({ "error": code });
        if let Error::Package(why) = &self {
            body["reason"] = why.as_str().into();
        }
        let mut response = (status, Json(body)).into_response();
        if let Error::Rate(seconds) | Error::Kicked(seconds) = self {
            response.headers_mut().insert(RETRY_AFTER, HeaderValue::from(seconds));
        }
        response
    }
}

/// SQLite's messages name tables and columns, never the values bound to a statement.
impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        // Every row refers to the account that asks, and what else it refers to is looked up in the same transaction. So this
        // account was deleted since its request began, and its sessions with it.
        if let rusqlite::Error::SqliteFailure(cause, _) = &e
            && cause.extended_code.get() == rusqlite::ffi::SQLITE_CONSTRAINT_FOREIGNKEY
        {
            return Error::Session;
        }
        Error::Internal(format!("database: {e}"))
    }
}

impl From<getrandom::Error> for Error {
    fn from(e: getrandom::Error) -> Self {
        Error::Internal(format!("random bytes: {e}"))
    }
}
