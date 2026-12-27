//! The routes under `/v1` and what they do. `openapi.json` describes them for others; the tests hold the two together.

use std::sync::Arc;
use std::time::Instant;

use axum::extract::{DefaultBodyLimit, FromRequest, FromRequestParts, Path, Request, State};
use axum::http::header::{AUTHORIZATION, CACHE_CONTROL, CONTENT_TYPE};
use axum::http::request::Parts;
use axum::http::{HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodRouter, delete, get, patch, post, put};
use axum::{Extension, Json, Router};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::credentials::{self, CHALLENGE_LIFE};
use crate::db::{Account, Friend, INVITE_LIFE, SESSION_LIFE};
use crate::error::Error;
use crate::rates::{self, Limit};
use crate::server::Peer;
use crate::{Hub, now};

mod bans;
mod blocks;
mod devices;
mod instances;
mod moderators;
mod mutes;
mod names;
mod packages;

/// The description of the API (OpenAPI 3.1), served as `/openapi.json`.
pub const DESCRIPTION: &str = include_str!("../openapi.json");
/// Bytes of a request's body at most, except an uploaded package.
pub const BODY: usize = 4 * 1024;

/// Where packages are uploaded.
const PACKAGES: &str = "/v1/packages";

/// A method, a path and what answers it.
type Route = (&'static str, &'static str, MethodRouter<Arc<Hub>>);

/// Every route there is; a test compares the list with the description.
fn routes() -> Vec<Route> {
    vec![
        ("get", "/openapi.json", get(description)),
        ("post", "/v1/challenges", post(challenge)),
        ("post", "/v1/accounts", post(register)),
        ("post", "/v1/sessions", post(sign_in)),
        ("delete", "/v1/session", delete(sign_out)),
        ("get", "/v1/account", get(account)),
        ("patch", "/v1/account", patch(hide)),
        ("delete", "/v1/account", delete(devices::delete_account)),
        ("post", "/v1/device-codes", post(devices::ask)),
        ("get", "/v1/devices", get(devices::list)),
        ("post", "/v1/devices", post(devices::add)),
        ("delete", "/v1/devices/{id}", delete(devices::remove)),
        ("post", "/v1/invite-codes", post(invite)),
        ("get", "/v1/friends", get(friends)),
        ("post", "/v1/friends", post(ask)),
        ("put", "/v1/friends/{id}", put(accept)),
        ("delete", "/v1/friends/{id}", delete(remove)),
        ("get", "/v1/blocks", get(blocks::list)),
        ("put", "/v1/blocks/{id}", put(blocks::block)),
        ("delete", "/v1/blocks/{id}", delete(blocks::unblock)),
        ("get", "/v1/instances", get(instances::list)),
        ("post", "/v1/instances", post(instances::open)),
        ("delete", "/v1/instances/{id}", delete(instances::close)),
        ("patch", "/v1/instances/{id}", patch(bans::lock)),
        ("get", "/v1/instances/{id}/players", get(bans::players)),
        ("delete", "/v1/instances/{id}/players/{account}", delete(bans::kick)),
        ("get", "/v1/instances/{id}/bans", get(bans::list)),
        ("put", "/v1/instances/{id}/bans/{account}", put(bans::ban)),
        ("delete", "/v1/instances/{id}/bans/{account}", delete(bans::unban)),
        ("get", "/v1/instances/{id}/moderators", get(moderators::list)),
        ("put", "/v1/instances/{id}/moderators/{account}", put(moderators::name)),
        (
            "delete",
            "/v1/instances/{id}/moderators/{account}",
            delete(moderators::remove),
        ),
        ("get", "/v1/instances/{id}/mutes", get(mutes::list)),
        ("put", "/v1/instances/{id}/mutes/{account}", put(mutes::mute)),
        ("delete", "/v1/instances/{id}/mutes/{account}", delete(mutes::unmute)),
        ("post", "/v1/instances/{id}/names", post(names::names)),
        ("post", "/v1/instances/{id}/links", post(instances::link)),
        ("post", "/v1/instances/{id}/tokens", post(instances::token)),
        ("post", "/v1/guests", post(instances::enter)),
        ("delete", "/v1/guests/{id}", delete(instances::leave)),
        ("get", PACKAGES, get(packages::list)),
        ("post", PACKAGES, post(packages::upload)),
        ("get", "/v1/packages/{id}", get(packages::download)),
        ("delete", "/v1/packages/{id}", delete(packages::remove)),
        ("get", "/v1/package-key", get(packages::key)),
    ]
}

pub fn router(hub: Arc<Hub>) -> Router {
    let all = routes().into_iter();
    all.fold(Router::new(), |r, (_, path, method)| r.route(path, method))
        .fallback(async || Error::Route)
        .method_not_allowed_fallback(async || Error::Method)
        .layer(DefaultBodyLimit::max(BODY))
        // Around the fallbacks too: strangers don't get to try paths for free.
        .layer(middleware::from_fn_with_state(hub.clone(), guard))
        .with_state(hub)
}

/// Whom the rates count a request for: its address, as `rates::who` writes it.
#[derive(Clone)]
struct Client(String);

/// Around every request: the rate of its address and the time it may take, body included.
async fn guard(State(hub): State<Arc<Hub>>, Extension(peer): Extension<Peer>, r: Request, next: Next) -> Response {
    let answer = async {
        let mut request = r;
        let who = rates::who(rates::client(peer.ip, request.headers(), &hub.trusted_proxies));
        hub.rates.take(Limit::Request, &who, Instant::now())?;
        request.extensions_mut().insert(Client(who));
        let upload = request.method() == Method::POST && request.uri().path() == PACKAGES;
        let patience = match upload {
            true => packages::patience(&hub, request.headers()),
            false => hub.patience,
        };
        (tokio::time::timeout(patience, next.run(request)).await).map_err(|_| Error::Slow)
    };
    let mut response = answer.await.into_response();
    // Answers hold tokens and codes.
    (response.headers_mut()).insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// A JSON body, refused with this API's errors.
struct Body<T>(T);

impl<S: Send + Sync, T: DeserializeOwned> FromRequest<S> for Body<T> {
    type Rejection = Error;

    async fn from_request(request: Request, state: &S) -> Result<Self, Error> {
        match Json::from_request(request, state).await {
            Ok(Json(body)) => Ok(Body(body)),
            Err(e) if e.status() == StatusCode::PAYLOAD_TOO_LARGE => Err(Error::TooLarge),
            Err(_) => Err(Error::Body),
        }
    }
}

/// The account whose session a request carries.
struct Me {
    account: Account,
    /// The id of the device it asks from.
    device: String,
    token_hash: String,
}

impl FromRequestParts<Arc<Hub>> for Me {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, hub: &Arc<Hub>) -> Result<Self, Error> {
        let header = parts.headers.get(AUTHORIZATION).and_then(|v| v.to_str().ok());
        let token = header.and_then(|v| v.strip_prefix("Bearer ")).ok_or(Error::Session)?;
        let token_hash = credentials::token_hash(token);
        let hash = token_hash.clone();
        let (account, device) = hub
            .db(move |db| db.session(&hash, now()))
            .await?
            .ok_or(Error::Session)?;
        hub.rates.take(Limit::Account, &account.id, Instant::now())?;
        Ok(Me {
            account,
            device,
            token_hash,
        })
    }
}

async fn description() -> impl IntoResponse {
    ([(CONTENT_TYPE, "application/json")], DESCRIPTION)
}

#[derive(Serialize)]
struct Challenge {
    challenge: String,
    expires_in: i64,
}

async fn challenge(State(hub): State<Arc<Hub>>) -> Result<(StatusCode, Json<Challenge>), Error> {
    let challenge = Challenge {
        challenge: hub.challenges.issue(now())?,
        expires_in: CHALLENGE_LIFE,
    };
    Ok((StatusCode::CREATED, Json(challenge)))
}

/// What a device proves itself with.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Register {
    name: String,
    invite: String,
    public_key: String,
    challenge: String,
    signature: String,
}

async fn register(
    State(hub): State<Arc<Hub>>,
    Extension(Client(client)): Extension<Client>,
    Body(new): Body<Register>,
) -> Result<(StatusCode, Json<Account>), Error> {
    hub.rates.take(Limit::Enter, &client, Instant::now())?;
    if !valid_name(&new.name) {
        return Err(Error::Name);
    }
    let message = credentials::register_message(&hub.host, &new.challenge, &new.name, &new.invite);
    hub.prove(&new.public_key, &new.signature, &message, &new.challenge)?;
    let register = move |db: &mut crate::db::Db| db.register(&new.name, &new.public_key, &new.invite, now());
    let account = hub.db(register).await?;
    eprintln!("civbb-hub: new account {}", account.id);
    Ok((StatusCode::CREATED, Json(account)))
}

/// ASCII, so that no two names look the same and none can turn the text around it.
fn valid_name(name: &str) -> bool {
    (3..=20).contains(&name.len()) && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

/// What a device signs in with.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SignIn {
    public_key: String,
    challenge: String,
    signature: String,
}

#[derive(Serialize)]
struct Session {
    token: String,
    expires_in: i64,
    account: Account,
}

async fn sign_in(
    State(hub): State<Arc<Hub>>,
    Extension(Client(client)): Extension<Client>,
    Body(device): Body<SignIn>,
) -> Result<(StatusCode, Json<Session>), Error> {
    hub.rates.take(Limit::Enter, &client, Instant::now())?;
    let message = credentials::sign_in_message(&hub.host, &device.challenge);
    hub.prove(&device.public_key, &device.signature, &message, &device.challenge)?;
    // Only who holds the key learns whether it has an account.
    let found = hub.db(move |db| db.device(&device.public_key)).await?;
    let (account, device) = found.ok_or(Error::UnknownDevice)?;
    hub.rates.take(Limit::SignIn, &account.id, Instant::now())?;
    let token = credentials::token()?;
    let hash = credentials::token_hash(&token);
    hub.db(move |db| db.sign_in(&device, &hash, now())).await?;
    let session = Session {
        token,
        expires_in: SESSION_LIFE,
        account,
    };
    Ok((StatusCode::CREATED, Json(session)))
}

async fn sign_out(State(hub): State<Arc<Hub>>, me: Me) -> Result<StatusCode, Error> {
    hub.db(move |db| db.sign_out(&me.token_hash)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// An account, as only its owner sees it.
#[derive(Serialize)]
struct Own {
    #[serde(flatten)]
    account: Account,
    hidden: bool,
}

async fn account(State(hub): State<Arc<Hub>>, me: Me) -> Result<Json<Own>, Error> {
    let id = me.account.id.clone();
    let hidden = hub.db(move |db| db.hidden(&id)).await?;
    let account = me.account;
    Ok(Json(Own { account, hidden }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Hide {
    hidden: bool,
}

async fn hide(State(hub): State<Arc<Hub>>, me: Me, Body(Hide { hidden }): Body<Hide>) -> Result<Json<Own>, Error> {
    let id = me.account.id.clone();
    hub.db(move |db| db.hide(&id, hidden)).await?;
    let account = me.account;
    Ok(Json(Own { account, hidden }))
}

#[derive(Serialize)]
struct Invite {
    code: String,
    expires_in: i64,
}

async fn invite(State(hub): State<Arc<Hub>>, me: Me) -> Result<(StatusCode, Json<Invite>), Error> {
    let limit = hub.invites_per_account;
    let code = hub
        .db(move |db| db.invite(Some((&me.account.id, limit)), INVITE_LIFE, now()))
        .await?;
    let invite = Invite {
        code,
        expires_in: INVITE_LIFE,
    };
    Ok((StatusCode::CREATED, Json(invite)))
}

#[derive(Serialize)]
struct Friends {
    friends: Vec<Friend>,
}

async fn friends(State(hub): State<Arc<Hub>>, me: Me) -> Result<Json<Friends>, Error> {
    let all = hub.clone();
    let list = move |db: &mut crate::db::Db| db.friends(&me.account.id, |who| all.whereabouts.of(who), now());
    let friends = hub.db(list).await?;
    Ok(Json(Friends { friends }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ask {
    name: String,
}

async fn ask(State(hub): State<Arc<Hub>>, me: Me, Body(ask): Body<Ask>) -> Result<Json<Friend>, Error> {
    hub.rates.take(Limit::Ask, &me.account.id, Instant::now())?;
    Ok(Json(hub.db(move |db| db.ask(&me.account.id, &ask.name, now())).await?))
}

async fn accept(State(hub): State<Arc<Hub>>, me: Me, Path(id): Path<String>) -> Result<Json<Friend>, Error> {
    Ok(Json(hub.db(move |db| db.accept(&me.account.id, &id, now())).await?))
}

async fn remove(State(hub): State<Arc<Hub>>, me: Me, Path(id): Path<String>) -> Result<StatusCode, Error> {
    hub.db(move |db| db.remove(&me.account.id, &id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn the_description_has_exactly_the_routes() {
        let api: serde_json::Value = serde_json::from_str(DESCRIPTION).unwrap();
        let mut described = BTreeSet::new();
        for (path, methods) in api["paths"].as_object().unwrap() {
            let methods = methods.as_object().unwrap().keys().filter(|m| *m != "parameters");
            described.extend(methods.map(|m| format!("{m} {path}")));
        }
        let routed = routes().into_iter().map(|(m, path, _)| format!("{m} {path}"));
        assert_eq!(described, routed.collect());
    }

    #[test]
    fn names_are_short_and_plain() {
        for good in ["abc", "Anna_99", "12345678901234567890"] {
            assert!(valid_name(good), "{good}");
        }
        for bad in [
            "",
            "ab",
            "123456789012345678901",
            "a b c",
            "\u{430}nna",
            "anna\n",
            "an\u{202e}na",
        ] {
            assert!(!valid_name(bad), "{bad:?}");
        }
    }
}
