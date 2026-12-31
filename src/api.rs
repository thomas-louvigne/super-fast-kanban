//! HTTP endpoints, described in OpenAPI.

use crate::{
    App,
    room::{self, Room, RoomError},
    slug::Slug,
    store::Format,
    users::{RenameError, Token, User},
    ws,
};
use axum::{
    Json,
    extract::{
        ConnectInfo, FromRequestParts, Path, Query, Request, State, WebSocketUpgrade,
        ws::rejection::WebSocketUpgradeRejection,
    },
    http::{HeaderMap, HeaderValue, StatusCode, header, request::Parts},
    middleware::Next,
    response::{AppendHeaders, Html, IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::Duration,
};
use utoipa::ToSchema;

#[derive(Debug)]
pub struct ApiError(StatusCode, &'static str, Option<Duration>);

#[derive(Serialize, ToSchema)]
pub struct ErrorBody {
    error: String,
}

impl ApiError {
    fn new(status: StatusCode, message: &'static str) -> Self {
        ApiError(status, message, None)
    }

    fn internal(e: impl std::fmt::Debug) -> Self {
        tracing::error!("{e:?}");
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "internal error")
    }

    fn too_many(wait: Duration) -> Self {
        ApiError(StatusCode::TOO_MANY_REQUESTS, "too many requests", Some(wait))
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut res = (self.0, Json(ErrorBody { error: self.1.into() })).into_response();
        if let Some(wait) = self.2 {
            let secs = wait.as_secs_f64().ceil() as u64;
            res.headers_mut().insert(header::RETRY_AFTER, secs.into());
        }
        res
    }
}

impl From<RoomError> for ApiError {
    fn from(e: RoomError) -> Self {
        match e {
            RoomError::Conflict => {
                Self::new(StatusCode::PRECONDITION_FAILED, "the document changed since that ETag")
            }
            RoomError::Missing => {
                Self::new(StatusCode::CONFLICT, "`old` is not in the text, read it again")
            }
            RoomError::Ambiguous => Self::new(
                StatusCode::CONFLICT,
                "`old` is in the text several times, add neighbouring lines to it",
            ),
            RoomError::TooLarge => Self::new(StatusCode::PAYLOAD_TOO_LARGE, "document too large"),
            RoomError::Broken | RoomError::BadUpdate => Self::internal(e),
        }
    }
}

/// Client IP, as seen by the reverse proxy when there is a trusted one.
fn client_ip(app: &App, headers: &HeaderMap, peer: SocketAddr) -> IpAddr {
    if app.config.trust_proxy {
        // The last entry is the one our proxy added, previous ones can be forged.
        let last = headers.get_all("x-forwarded-for").iter().next_back();
        let ip = last
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit(',').next())
            .and_then(|v| v.trim().parse().ok());
        if let Some(ip) = ip {
            return ip;
        }
    }
    peer.ip()
}

pub async fn rate_limit(
    State(app): State<Arc<App>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    req: Request,
    next: Next,
) -> Response {
    match app.requests.check(client_ip(&app, req.headers(), peer)) {
        Ok(()) => next.run(req).await,
        Err(wait) => ApiError::too_many(wait).into_response(),
    }
}

/// The caller's identity: `?token=`, then `Authorization: Bearer`, then cookie.
/// Anyone without a valid token gets a new one.
pub struct Identity {
    token: Token,
    /// A link must not be able to replace the identity a browser remembers.
    from_link: bool,
}

impl FromRequestParts<Arc<App>> for Identity {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        _: &Arc<App>,
    ) -> Result<Self, Self::Rejection> {
        #[derive(Deserialize)]
        struct TokenQuery {
            token: String,
        }
        let query = Query::<TokenQuery>::try_from_uri(&parts.uri).ok();
        let bearer = parts
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok()?.strip_prefix("Bearer "));
        let cookie = parts
            .headers
            .get_all(header::COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|v| v.split(';'))
            .find_map(|c| c.trim().strip_prefix("fk_token="));
        if let Some(token) = query.and_then(|q| Token::parse(&q.token)) {
            return Ok(Identity { token, from_link: true });
        }
        let token = bearer.into_iter().chain(cookie).find_map(Token::parse);
        Ok(Identity { token: token.unwrap_or_else(Token::random), from_link: false })
    }
}

impl Identity {
    /// Lets browsers remember the identity for a year.
    fn cookie(&self, app: &App) -> Option<AppendHeaders<[(header::HeaderName, String); 1]>> {
        if self.from_link {
            return None;
        }
        let secure = if app.config.base_url().starts_with("https:") { "; Secure" } else { "" };
        let value = format!(
            "fk_token={}; Path=/; Max-Age=31536000; HttpOnly; SameSite=Lax{secure}",
            self.token.as_str()
        );
        Some(AppendHeaders([(header::SET_COOKIE, value)]))
    }
}

#[derive(Serialize, ToSchema)]
pub struct Me {
    /// Secret to send back (`Authorization: Bearer` or `?token=`) to keep this identity.
    token: String,
    #[serde(flatten)]
    user: User,
}

#[derive(Deserialize, ToSchema)]
pub struct Rename {
    /// 1 to 40 characters.
    #[schema(example = "Zoé")]
    name: String,
}

#[derive(Deserialize, ToSchema)]
pub struct NewDoc {
    #[serde(default)]
    format: Format,
    #[serde(default)]
    content: String,
}

#[derive(Deserialize, ToSchema)]
pub struct DocContent {
    content: String,
}

#[derive(Deserialize, ToSchema)]
pub struct Passage {
    /// Exact passage to replace, present only once in the text.
    #[schema(example = "- [ ] first card")]
    old: String,
    #[schema(example = "- [x] first card")]
    new: String,
}

#[derive(Serialize, ToSchema)]
pub struct DocInfo {
    #[schema(example = "abc1-def2-ghi3")]
    slug: String,
    /// Link to share. Also the WebSocket address, with the ws(s) scheme.
    url: String,
    format: Format,
    content: String,
}

fn etag(text: &str) -> String {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    format!("\"{:016x}\"", hasher.finish())
}

fn doc_response(app: &App, room: &Room, status: StatusCode) -> Result<Response, ApiError> {
    let content = room.text()?;
    let tag = etag(&content);
    let info = DocInfo {
        slug: room.slug.to_string(),
        url: format!("{}/{}", app.config.base_url(), room.slug),
        format: room.format,
        content,
    };
    Ok((status, [(header::ETAG, tag)], Json(info)).into_response())
}

async fn find(app: &App, slug: &str) -> Result<Arc<Room>, ApiError> {
    let missing = || ApiError::new(StatusCode::NOT_FOUND, "no such document");
    let slug = Slug::parse(slug).ok_or_else(missing)?;
    app.room(&slug).await.map_err(ApiError::internal)?.ok_or_else(missing)
}

fn check_size(app: &App, content: &str) -> Result<(), ApiError> {
    if content.len() > app.config.max_doc_bytes {
        return Err(RoomError::TooLarge.into());
    }
    Ok(())
}

/// Create a document
#[utoipa::path(post, path = "/api/docs", tag = "documents", request_body = NewDoc, responses(
    (status = 201, body = DocInfo),
    (status = 413, body = ErrorBody, description = "Content too large"),
    (status = 429, body = ErrorBody, description = "Too many creations, see Retry-After"),
    (status = 507, body = ErrorBody, description = "The server is full"),
))]
pub async fn create_doc(
    State(app): State<Arc<App>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(new): Json<NewDoc>,
) -> Result<Response, ApiError> {
    check_size(&app, &new.content)?;
    if app.store.used() >= app.config.max_total_bytes {
        return Err(ApiError::new(StatusCode::INSUFFICIENT_STORAGE, "the server is full"));
    }
    let ip = client_ip(&app, &headers, peer);
    app.creations.check(ip).and_then(|_| app.daily.check(ip)).map_err(ApiError::too_many)?;
    let slug = Slug::random();
    let key = app.key(&slug).await.map_err(ApiError::internal)?;
    let (store, file_key) = (app.store.clone(), key.clone());
    tokio::task::spawn_blocking(move || {
        store.create(&file_key, new.format, &room::state_of(&new.content))
    })
    .await
    .map_err(ApiError::internal)?
    .map_err(ApiError::internal)?;
    let room = app.load(&slug, key).await.map_err(ApiError::internal)?;
    let room = room.ok_or_else(|| ApiError::internal("the new document is missing"))?;
    doc_response(&app, &room, StatusCode::CREATED)
}

/// Read a document
#[utoipa::path(get, path = "/api/docs/{slug}", tag = "documents",
    params(("slug" = String, Path, example = "abc1-def2-ghi3")),
    responses(
        (status = 200, body = DocInfo, headers(("ETag" = String, description = "Version of the text"))),
        (status = 404, body = ErrorBody),
    ))]
pub async fn get_doc(
    State(app): State<Arc<App>>,
    Path(slug): Path<String>,
) -> Result<Response, ApiError> {
    let room = find(&app, &slug).await?;
    doc_response(&app, &room, StatusCode::OK)
}

/// Replace the text of a document
///
/// Only the differences are applied, and connected editors see them live.
/// Send the `ETag` you read as `If-Match` to avoid overwriting newer edits.
#[utoipa::path(put, path = "/api/docs/{slug}", tag = "documents", request_body = DocContent,
    params(
        ("slug" = String, Path, example = "abc1-def2-ghi3"),
        ("If-Match" = Option<String>, Header, description = "ETag this edit is based on"),
    ),
    responses(
        (status = 200, body = DocInfo),
        (status = 404, body = ErrorBody),
        (status = 412, body = ErrorBody, description = "The document changed since that ETag"),
        (status = 413, body = ErrorBody, description = "Content too large"),
    ))]
pub async fn put_doc(
    State(app): State<Arc<App>>,
    Path(slug): Path<String>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(doc): Json<DocContent>,
) -> Result<Response, ApiError> {
    check_size(&app, &doc.content)?;
    let wait = app.traffic.charge(client_ip(&app, &headers, peer), doc.content.len());
    if !wait.is_zero() {
        return Err(ApiError::too_many(wait));
    }
    let room = find(&app, &slug).await?;
    let if_match = headers.get(header::IF_MATCH);
    room.edit(|current| {
        if if_match.is_none_or(|tag| tag == "*" || *tag == *etag(current)) {
            Ok(doc.content)
        } else {
            Err(RoomError::Conflict)
        }
    })?;
    room.clone().persist(app.store.clone()).await.map_err(ApiError::internal)?;
    doc_response(&app, &room, StatusCode::OK)
}

/// Replace one passage of a document
///
/// The rest of the text is left alone, so newer edits cannot be overwritten.
/// Nothing changes unless `old` is in the text exactly once.
#[utoipa::path(patch, path = "/api/docs/{slug}", tag = "documents", request_body = Passage,
    params(("slug" = String, Path, example = "abc1-def2-ghi3")),
    responses(
        (status = 204, description = "Replaced"),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody, description = "`old` is missing, or present several times"),
        (status = 413, body = ErrorBody, description = "Content too large"),
        (status = 429, body = ErrorBody, description = "Too many requests, see Retry-After"),
    ))]
pub async fn patch_doc(
    State(app): State<Arc<App>>,
    Path(slug): Path<String>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(Passage { old, new }): Json<Passage>,
) -> Result<StatusCode, ApiError> {
    let room = find(&app, &slug).await?;
    // The whole document is compared and saved, however small the passage.
    let cost = room.text()?.len() + new.len();
    let wait = app.traffic.charge(client_ip(&app, &headers, peer), cost);
    if !wait.is_zero() {
        return Err(ApiError::too_many(wait));
    }
    room.edit(|current| {
        let text = room::replace_passage(current, &old, &new)?;
        // Live editing can exceed the limit: still let such a text shrink.
        if text.len() > app.config.max_doc_bytes && text.len() > current.len() {
            return Err(RoomError::TooLarge);
        }
        Ok(text)
    })?;
    room.clone().persist(app.store.clone()).await.map_err(ApiError::internal)?;
    Ok(StatusCode::NO_CONTENT)
}

/// Get your identity, creating it if needed
#[utoipa::path(get, path = "/api/me", tag = "users", security((), ("token" = [])),
    responses((status = 200, body = Me)))]
pub async fn get_me(State(app): State<Arc<App>>, id: Identity) -> Response {
    let me = Me { token: id.token.as_str().into(), user: app.users.get(&id.token) };
    (id.cookie(&app), Json(me)).into_response()
}

/// Change your name
#[utoipa::path(put, path = "/api/me", tag = "users", request_body = Rename,
    security((), ("token" = [])),
    responses(
        (status = 200, body = Me),
        (status = 422, body = ErrorBody, description = "Invalid name"),
        (status = 429, body = ErrorBody, description = "Too many changes, see Retry-After"),
    ))]
pub async fn put_me(
    State(app): State<Arc<App>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    id: Identity,
    Json(rename): Json<Rename>,
) -> Result<Response, ApiError> {
    app.daily.check(client_ip(&app, &headers, peer)).map_err(ApiError::too_many)?;
    let user = app.users.rename(&id.token, &rename.name).await.map_err(|e| match e {
        RenameError::Invalid => {
            ApiError::new(StatusCode::UNPROCESSABLE_ENTITY, "name must be 1 to 40 characters")
        }
        RenameError::Full => {
            ApiError::new(StatusCode::INSUFFICIENT_STORAGE, "too many custom names")
        }
        RenameError::Io(e) => ApiError::internal(e),
    })?;
    Ok((id.cookie(&app), Json(Me { token: id.token.as_str().into(), user })).into_response())
}

/// How to read and edit a document, for AI assistants.
pub async fn llms(State(app): State<Arc<App>>) -> String {
    include_str!("../web/llms.txt").replace("{base}", &app.config.base_url())
}

/// The web client; it finds out by itself which document to open.
pub async fn page() -> Response {
    const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; \
        connect-src 'self'; img-src 'self'; base-uri 'none'; form-action 'none'; \
        frame-ancestors 'none'";
    let headers = [(header::CONTENT_SECURITY_POLICY, CSP), (header::VARY, "Accept")];
    (headers, Html(include_str!("../web/index.html"))).into_response()
}

/// Open a document: web page, raw text, or live editing over WebSocket
///
/// Browsers (`Accept: text/html`) get the web client, others the raw text.
/// A WebSocket handshake on this URL starts a session with the y-websocket
/// protocol; the shared `Y.Text` is named `content`. The handshake response
/// carries the identity in `x-user-token`, for clients without cookies.
#[utoipa::path(get, path = "/{slug}", tag = "documents",
    params(
        ("slug" = String, Path, example = "abc1-def2-ghi3"),
        ("token" = Option<String>, Query, description = "Identity token"),
    ),
    responses(
        (status = 101, description = "WebSocket session"),
        (status = 200, body = String, content_type = "text/plain"),
        (status = 404, body = ErrorBody),
        (status = 503, body = ErrorBody, description = "Too many connections"),
    ))]
pub async fn open_doc(
    State(app): State<Arc<App>>,
    Path(slug): Path<String>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    id: Identity,
    headers: HeaderMap,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Result<Response, ApiError> {
    let found = find(&app, &slug).await;
    let cookie = id.cookie(&app);
    let accept = headers.get(header::ACCEPT).and_then(|v| v.to_str().ok()).unwrap_or("");
    if upgrade.is_err() && accept.contains("text/html") {
        let status = found.map_or_else(|e| e.0, |_| StatusCode::OK);
        return Ok((status, cookie, page().await).into_response());
    }
    let room = found?;
    let Ok(upgrade) = upgrade else {
        return Ok((cookie, [(header::VARY, "Accept")], room.text()?).into_response());
    };
    let full = || ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "too many connections");
    if room.connections() >= app.config.max_conns_per_doc {
        return Err(full());
    }
    let permit = app.conns.clone().try_acquire_owned().map_err(|_| full())?;
    let ip = client_ip(&app, &headers, peer);
    let place = app.ip_conns.acquire(ip, app.config.max_conns_per_ip).ok_or_else(full)?;
    let token = HeaderValue::from_str(id.token.as_str()).map_err(ApiError::internal)?;
    // Leaves room for the protocol framing around the largest accepted update.
    let max = app.config.max_state_bytes() + 1024;
    let res = upgrade
        .max_message_size(max)
        .max_frame_size(max)
        .on_upgrade(move |socket| ws::run(app, room, id.token, socket, ip, (permit, place)));
    Ok((cookie, [("x-user-token", token)], res).into_response())
}
