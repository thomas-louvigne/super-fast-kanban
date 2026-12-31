mod api;
pub mod config;
mod crypt;
mod decode;
mod legacy;
mod limit;
mod room;
mod slug;
mod store;
mod users;
mod ws;

use axum::{
    extract::DefaultBodyLimit,
    http::{HeaderName, HeaderValue, header},
    middleware,
    response::IntoResponse,
    routing::get,
};
use config::Config;
use crypt::Key;
use limit::{IpConns, IpLimiter};
use room::Room;
use slug::Slug;
use std::{collections::HashMap, future::Future, net::SocketAddr, sync::Arc, time::Duration};
use store::Store;
use tokio::{
    net::TcpListener,
    sync::{Mutex, Semaphore, watch},
};
use tower_http::{cors::CorsLayer, set_header::SetResponseHeaderLayer};
use users::Users;
use utoipa::{
    Modify, OpenApi,
    openapi::security::{Http, HttpAuthScheme, SecurityScheme},
};
use utoipa_axum::{router::OpenApiRouter, routes};
use utoipa_swagger_ui::SwaggerUi;

/// Each derivation of a document key takes 19 MiB and a core for a moment.
const MAX_DERIVATIONS: usize = 4;
const SAVE_EVERY: Duration = Duration::from_secs(2);
const DELETE_UNUSED_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
/// Live editing traffic per IP: bounds what hostile clients can make the server
/// encode, and keep in memory for slow readers.
const TRAFFIC_BURST: f64 = 64.0 * 1024.0 * 1024.0;
const TRAFFIC_PER_SEC: f64 = 4.0 * 1024.0 * 1024.0;

pub struct App {
    config: Config,
    store: Arc<Store>,
    users: Users,
    rooms: Mutex<HashMap<Slug, Arc<Room>>>,
    requests: IpLimiter,
    creations: IpLimiter,
    daily: IpLimiter,
    traffic: IpLimiter,
    derivations: Arc<Semaphore>,
    conns: Arc<Semaphore>,
    ip_conns: Arc<IpConns>,
    stopping: watch::Sender<bool>,
}

impl App {
    /// Returns the live document, loading it from disk if needed.
    async fn room(&self, slug: &Slug) -> anyhow::Result<Option<Arc<Room>>> {
        if let Some(room) = live(&*self.rooms.lock().await, slug) {
            return Ok(Some(room));
        }
        // Slow, so done without holding up the other documents.
        let key = self.key(slug).await?;
        self.load(slug, key).await
    }

    async fn key(&self, slug: &Slug) -> anyhow::Result<Key> {
        let (permit, slug) = (self.derivations.clone().acquire_owned().await?, slug.clone());
        let derive = move || {
            // Held by the thread: a cancelled request does not stop it.
            let _permit = permit;
            Key::of_slug(&slug)
        };
        Ok(tokio::task::spawn_blocking(derive).await?)
    }

    async fn load(&self, slug: &Slug, key: Key) -> anyhow::Result<Option<Arc<Room>>> {
        // Held while loading so a document is never live twice.
        // shortcut: loads are serialized, use a per-slug lock if the disk gets slow.
        let mut rooms = self.rooms.lock().await;
        if let Some(room) = live(&rooms, slug) {
            return Ok(Some(room));
        }
        let (store, name, max) = (self.store.clone(), slug.clone(), self.config.max_state_bytes());
        let loaded = tokio::task::spawn_blocking(move || {
            let room = Room::load(&store, &name, key, max)?;
            // Opening a document counts as using it.
            if let Some(room) = &room {
                room.touch(&store);
            }
            anyhow::Ok(room)
        })
        .await??;
        let room = loaded.map(Arc::new);
        if let Some(room) = &room {
            rooms.insert(slug.clone(), room.clone());
        }
        Ok(room)
    }

    /// Saves modified documents and unloads the ones nobody uses.
    async fn save_all(&self) {
        let dirty: Vec<_> = {
            let mut rooms = self.rooms.lock().await;
            rooms.retain(|_, r| {
                !r.is_broken() && (r.is_dirty() || Arc::strong_count(r) > 1)
            });
            rooms.values().filter(|r| r.is_dirty()).cloned().collect()
        };
        for room in dirty {
            if let Err(e) = room.persist(self.store.clone()).await {
                tracing::error!("cannot save a document: {e:#}");
            }
        }
    }

    async fn delete_unused(&self) {
        // Held meanwhile so that no document is opened while being deleted.
        let rooms = self.rooms.lock().await;
        let (store, live) = (self.store.clone(), rooms.values().cloned().collect::<Vec<_>>());
        let deleted = tokio::task::spawn_blocking(move || {
            live.iter().for_each(|room| room.touch(&store));
            store.delete_unused()
        });
        match deleted.await.map_err(anyhow::Error::from).and_then(|r| Ok(r?)) {
            Ok(0) => {}
            Ok(n) => tracing::info!("deleted {n} unused documents"),
            Err(e) => tracing::error!("cannot delete unused documents: {e:#}"),
        }
    }
}

fn live(rooms: &HashMap<Slug, Arc<Room>>, slug: &Slug) -> Option<Arc<Room>> {
    rooms.get(slug).filter(|r| !r.is_broken()).cloned()
}

#[derive(OpenApi)]
#[openapi(
    info(title = "super-fast-kanban", description = "Collaborative markdown and org-mode documents."),
    modifiers(&TokenAuth)
)]
struct ApiDoc;

struct TokenAuth;

impl Modify for TokenAuth {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        openapi.components.get_or_insert_with(Default::default).add_security_scheme(
            "token",
            SecurityScheme::Http(Http::new(HttpAuthScheme::Bearer)),
        );
    }
}

async fn asset(mime: &'static str, body: &'static str) -> impl IntoResponse {
    ([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "no-cache")], body)
}

fn router(app: Arc<App>) -> axum::Router {
    let (router, openapi) = OpenApiRouter::with_openapi(ApiDoc::openapi())
        .routes(routes!(api::create_doc))
        .routes(routes!(api::get_doc, api::put_doc, api::patch_doc))
        .routes(routes!(api::get_me, api::put_me))
        .routes(routes!(api::open_doc))
        .split_for_parts();
    let header = |name: HeaderName, value| {
        SetResponseHeaderLayer::overriding(name, HeaderValue::from_static(value))
    };
    router
        .route("/", get(api::page))
        .route("/why", get(api::page))
        .route("/llms.txt", get(api::llms))
        .route("/assets/app.js", get(|| asset("text/javascript", include_str!("../web/dist/app.js"))))
        .route("/assets/style.css", get(|| asset("text/css", include_str!("../web/style.css"))))
        .route("/assets/logo.svg", get(|| asset("image/svg+xml", include_str!("../web/logo.svg"))))
        .merge(SwaggerUi::new("/swagger").url("/api/openapi.json", openapi))
        // JSON escaping can double the size of a text.
        .layer(DefaultBodyLimit::max(app.config.max_doc_bytes * 2 + 1024))
        .layer(middleware::from_fn_with_state(app.clone(), api::rate_limit))
        // Third-party web apps are welcome; cookies stay same-site.
        .layer(CorsLayer::permissive().expose_headers([header::ETAG, header::RETRY_AFTER]))
        // Links are secrets: keep them out of Referer headers and search engines.
        .layer(header(header::REFERRER_POLICY, "no-referrer"))
        .layer(header(HeaderName::from_static("x-robots-tag"), "noindex"))
        .layer(header(header::X_CONTENT_TYPE_OPTIONS, "nosniff"))
        .with_state(app)
}

pub async fn serve(
    listener: TcpListener,
    config: Config,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> anyhow::Result<()> {
    let minute = Duration::from_secs(60);
    let app = Arc::new(App {
        store: Arc::new(Store::open(&config.data_dir)?),
        users: Users::open(&config.data_dir)?,
        rooms: Default::default(),
        requests: IpLimiter::new(config.requests_per_min, minute),
        creations: IpLimiter::new(config.creations_per_min, minute),
        daily: IpLimiter::new(config.creations_per_day, 24 * 60 * minute),
        traffic: IpLimiter::with_rate(TRAFFIC_BURST, TRAFFIC_PER_SEC),
        derivations: Arc::new(Semaphore::new(MAX_DERIVATIONS)),
        conns: Arc::new(Semaphore::new(config.max_conns)),
        ip_conns: Default::default(),
        stopping: watch::Sender::new(false),
        config,
    });
    let saver = tokio::spawn({
        let app = app.clone();
        async move {
            loop {
                tokio::time::sleep(SAVE_EVERY).await;
                app.save_all().await;
            }
        }
    });
    let cleaner = tokio::spawn({
        let app = app.clone();
        async move {
            loop {
                app.delete_unused().await;
                tokio::time::sleep(DELETE_UNUSED_EVERY).await;
            }
        }
    });
    let service = router(app.clone()).into_make_service_with_connect_info::<SocketAddr>();
    let stopping = app.clone();
    let served = axum::serve(listener, service)
        .with_graceful_shutdown(async move {
            shutdown.await;
            stopping.stopping.send_replace(true);
        })
        .await;
    saver.abort();
    cleaner.abort();
    app.save_all().await;
    Ok(served?)
}
