use clap::Parser;
use super_fast_kanban::{config::Config, serve};
use futures_util::{SinkExt, StreamExt};
use reqwest::{Client, StatusCode};
use serde_json::{Value, json};
use std::{path::Path, time::Duration};
use tokio::{net::TcpListener, sync::oneshot, task::JoinHandle, time::timeout};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message as Frame};
use yrs::{
    Doc, GetString, Map, ReadTxn, StateVector, Text, TextRef, Transact, Update,
    sync::{Awareness, Message, SyncMessage},
    updates::{decoder::Decode, encoder::Encode},
};

struct Server {
    addr: String,
    stop: oneshot::Sender<()>,
    task: JoinHandle<anyhow::Result<()>>,
}

impl Server {
    async fn start(dir: &Path, args: &[&str]) -> Self {
        let mut config = Config::parse_from([&["test"], args].concat());
        config.data_dir = dir.to_owned();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let (stop, stopped) = oneshot::channel();
        let task = tokio::spawn(serve(listener, config, async { drop(stopped.await) }));
        Server { addr, stop, task }
    }

    async fn stop(self) {
        self.stop.send(()).unwrap();
        timeout(Duration::from_secs(10), self.task).await.unwrap().unwrap().unwrap();
    }

    fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.addr)
    }

    async fn create(&self, body: Value) -> String {
        let res = Client::new().post(self.url("/api/docs")).json(&body).send().await.unwrap();
        assert_eq!(res.status(), StatusCode::CREATED);
        res.json::<Value>().await.unwrap()["slug"].as_str().unwrap().to_owned()
    }

    async fn text(&self, slug: &str) -> String {
        reqwest::get(self.url(&format!("/{slug}"))).await.unwrap().text().await.unwrap()
    }

    async fn wait_text(&self, slug: &str, expected: &str) {
        for _ in 0..100 {
            if self.text(slug).await == expected {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(self.text(slug).await, expected);
    }
}

/// Neither the names of the files nor their content reveal the secrets.
fn assert_nothing_in_clear(dir: &Path, secrets: &[&str]) {
    let files: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap()).collect();
    assert!(!files.is_empty());
    for file in files {
        let name = file.file_name().into_string().unwrap();
        let bytes = [name.as_bytes(), &std::fs::read(file.path()).unwrap()].concat();
        for secret in secrets {
            let found = bytes.windows(secret.len()).any(|w| w == secret.as_bytes());
            assert!(!found, "{secret:?} is in clear in {name}");
        }
    }
}

/// A replica that survives disconnections, like an editor would.
struct Peer {
    awareness: Awareness,
    text: TextRef,
}

type Socket = WebSocketStream<MaybeTlsStream<tokio::net::TcpStream>>;

impl Peer {
    fn new() -> Self {
        let doc = Doc::new();
        let text = doc.get_or_insert_text("content");
        Peer { awareness: Awareness::new(doc), text }
    }

    fn text(&self) -> String {
        self.text.get_string(&self.awareness.doc().transact())
    }

    fn insert(&self, at: u32, s: &str) {
        self.text.insert(&mut self.awareness.doc().transact_mut(), at, s);
    }

    async fn connect(&self, server: &Server, slug: &str) -> Socket {
        let (mut ws, res) =
            connect_async(format!("ws://{}/{slug}", server.addr)).await.unwrap();
        assert!(res.headers().contains_key("x-user-token"));
        let sv = self.awareness.doc().transact().state_vector();
        send(&mut ws, Message::Sync(SyncMessage::SyncStep1(sv))).await;
        ws
    }

    /// Processes server messages until `done`.
    async fn run_until(&mut self, ws: &mut Socket, done: impl Fn(&Peer) -> bool) {
        timeout(Duration::from_secs(5), async {
            while !done(self) {
                let Frame::Binary(bytes) = ws.next().await.unwrap().unwrap() else { continue };
                match Message::decode_v1(&bytes).unwrap() {
                    Message::Sync(SyncMessage::SyncStep1(sv)) => {
                        let u = self.awareness.doc().transact().encode_state_as_update_v1(&sv);
                        send(ws, Message::Sync(SyncMessage::SyncStep2(u))).await;
                    }
                    Message::Sync(SyncMessage::SyncStep2(u) | SyncMessage::Update(u)) => {
                        let u = Update::decode_v1(&u).unwrap();
                        self.awareness.doc().transact_mut().apply_update(u).unwrap();
                    }
                    Message::Awareness(u) => self.awareness.apply_update(u).unwrap(),
                    _ => {}
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("timed out, text is {:?}", self.text()));
    }
}

async fn send(ws: &mut Socket, msg: Message) {
    ws.send(Frame::Binary(msg.encode_v1().into())).await.unwrap();
}

#[tokio::test]
async fn offline_edits_merge_even_across_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let server = Server::start(dir.path(), &[]).await;
    let slug = server.create(json!({"content": "base\n", "format": "org"})).await;

    let (mut a, mut b) = (Peer::new(), Peer::new());
    for peer in [&mut a, &mut b] {
        let mut ws = peer.connect(&server, &slug).await;
        peer.run_until(&mut ws, |p| p.text() == "base\n").await;
    }
    server.stop().await;

    // Both edit while the server is down.
    a.insert(0, "A ");
    b.insert(5, "B\n");

    let server = Server::start(dir.path(), &[]).await;
    let mut ws_a = a.connect(&server, &slug).await;
    let mut ws_b = b.connect(&server, &slug).await;
    // Together: each needs the other to answer the server.
    tokio::join!(
        a.run_until(&mut ws_a, |p| p.text() == "A base\nB\n"),
        b.run_until(&mut ws_b, |p| p.text() == "A base\nB\n"),
    );
    server.wait_text(&slug, "A base\nB\n").await;

    server.stop().await;
    assert_nothing_in_clear(dir.path(), &[&slug, "base"]);
}

#[tokio::test]
async fn rest_edits_are_live_and_guarded_by_etag() {
    let dir = tempfile::tempdir().unwrap();
    let server = Server::start(dir.path(), &[]).await;
    let slug = server.create(json!({"content": "un\ndeux\n"})).await;
    let mut peer = Peer::new();
    let mut ws = peer.connect(&server, &slug).await;
    peer.run_until(&mut ws, |p| p.text() == "un\ndeux\n").await;

    let http = Client::new();
    let url = server.url(&format!("/api/docs/{slug}"));
    let etag = http.get(&url).send().await.unwrap().headers()["etag"].clone();
    let put = |content: &'static str| {
        http.put(&url).header("if-match", etag.clone()).json(&json!({"content": content})).send()
    };
    assert_eq!(put("un\ndeux 🎉\n").await.unwrap().status(), StatusCode::OK);
    peer.run_until(&mut ws, |p| p.text() == "un\ndeux 🎉\n").await;
    assert_nothing_in_clear(dir.path(), &[&slug, "deux"]);
    assert_eq!(put("écrasé").await.unwrap().status(), StatusCode::PRECONDITION_FAILED);
    assert_eq!(server.text(&slug).await, "un\ndeux 🎉\n");
}

#[tokio::test]
async fn a_passage_can_be_replaced_alone() {
    let dir = tempfile::tempdir().unwrap();
    let server = Server::start(dir.path(), &["--max-doc-bytes=100"]).await;
    let slug = server.create(json!({"content": "- [ ] été 🎉\n- [ ] b\n"})).await;
    let mut peer = Peer::new();
    let mut ws = peer.connect(&server, &slug).await;
    peer.run_until(&mut ws, |p| !p.text().is_empty()).await;

    let patch = async |slug: &str, old: &str, new: &str| {
        let url = server.url(&format!("/api/docs/{slug}"));
        let body = json!({"old": old, "new": new});
        Client::new().patch(url).json(&body).send().await.unwrap().status()
    };
    assert_eq!(patch(&slug, "[ ] b", "[x] b").await, StatusCode::NO_CONTENT);
    peer.run_until(&mut ws, |p| p.text() == "- [ ] été 🎉\n- [x] b\n").await;
    assert_eq!(patch(&slug, "[ ] b", "[x] b").await, StatusCode::CONFLICT);
    assert_eq!(patch(&slug, "- [", "").await, StatusCode::CONFLICT);
    assert_eq!(patch(&slug, "b", &"x".repeat(100)).await, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(patch("zzzz-zzzz-zzzz", "b", "c").await, StatusCode::NOT_FOUND);
    assert_eq!(server.text(&slug).await, "- [ ] été 🎉\n- [x] b\n");

    let guide = server.text("llms.txt").await;
    assert!(guide.contains("/api/docs/SLUG") && !guide.contains("{base}"));
}

#[tokio::test]
async fn presence_is_named_by_the_server_and_cleared_on_disconnect() {
    let dir = tempfile::tempdir().unwrap();
    let server = Server::start(dir.path(), &[]).await;
    let slug = server.create(json!({})).await;

    let http = Client::new();
    let me: Value = http.get(server.url("/api/me")).send().await.unwrap().json().await.unwrap();
    let token = me["token"].as_str().unwrap();
    let renamed = http
        .put(server.url("/api/me"))
        .bearer_auth(token)
        .json(&json!({"name": "Zoé"}))
        .send()
        .await
        .unwrap();
    assert_eq!(renamed.status(), StatusCode::OK);

    let mut a = Peer::new();
    a.awareness.set_local_state(json!({"user": {"color": "red;position:fixed"}})).unwrap();
    let id = a.awareness.client_id();
    let mut ws_a = a.connect(&server, &format!("{slug}?token={token}")).await;
    send(&mut ws_a, Message::Awareness(a.awareness.update().unwrap())).await;

    let mut b = Peer::new();
    let mut ws_b = b.connect(&server, &slug).await;
    let name = move |p: &Peer| p.awareness.state::<Value>(id).map(|s| s["user"]["name"].clone());
    b.run_until(&mut ws_b, |p| name(p) == Some("Zoé".into())).await;
    let user = b.awareness.state::<Value>(id).unwrap()["user"].clone();
    assert_eq!(user["color"], me["color"], "unsafe color must be replaced");
    drop(ws_a);
    b.run_until(&mut ws_b, |p| name(p).is_none()).await;
}

#[tokio::test]
async fn limits_and_bad_input() {
    let dir = tempfile::tempdir().unwrap();
    let args = ["--max-doc-bytes", "1000", "--creations-per-min", "2", "--max-conns-per-doc", "1"];
    let server = Server::start(dir.path(), &args).await;
    let slug = server.create(json!({"content": "ok"})).await;
    let http = Client::new();

    for path in ["/zzzz-zzzz-zzzz", "/nope", "/api/docs/zzzz-zzzz-zzzz", "/..%2Fusers"] {
        let res = http.get(server.url(path)).send().await.unwrap();
        assert_eq!(res.status(), StatusCode::NOT_FOUND, "{path}");
    }
    let post = |content: String| {
        http.post(server.url("/api/docs")).json(&json!({ "content": content })).send()
    };
    assert_eq!(post("x".repeat(1001)).await.unwrap().status(), StatusCode::PAYLOAD_TOO_LARGE);
    server.create(json!({})).await;
    let res = post(String::new()).await.unwrap();
    assert_eq!(res.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(res.headers().contains_key("retry-after"));

    // Garbage and oversized updates close the connection without any effect.
    let big = Doc::new();
    let text = big.get_or_insert_text("content");
    text.insert(&mut big.transact_mut(), 0, &"x".repeat(4000));
    let big = big.transact().encode_state_as_update_v1(&StateVector::default());
    let garbage = vec![0, 2, 3, 9, 9, 9];
    for bytes in [garbage, Message::Sync(SyncMessage::Update(big)).encode_v1()] {
        let peer = Peer::new();
        // The previous connection may take a moment to be released.
        let mut ws = loop {
            match connect_async(format!("ws://{}/{slug}", server.addr)).await {
                Ok((ws, _)) => break ws,
                Err(_) => tokio::time::sleep(Duration::from_millis(20)).await,
            }
        };
        assert!(connect_async(format!("ws://{}/{slug}", server.addr)).await.is_err());
        ws.send(Frame::Binary(bytes.into())).await.unwrap();
        let closed = async { while !matches!(ws.next().await, None | Some(Err(_) | Ok(Frame::Close(_)))) {} };
        timeout(Duration::from_secs(5), closed).await.unwrap();
        drop(peer);
    }
    assert_eq!(server.text(&slug).await, "ok");
}

#[tokio::test]
async fn browsers_get_the_web_client() {
    let dir = tempfile::tempdir().unwrap();
    let server = Server::start(dir.path(), &[]).await;
    let slug = server.create(json!({"content": "brut"})).await;
    let get = |path: &str| Client::new().get(server.url(path)).header("accept", "text/html").send();
    for (path, status) in [("/", 200), ("/why", 200), (&*format!("/{slug}"), 200), ("/zzzz-zzzz-zzzz", 404)] {
        let res = get(path).await.unwrap();
        assert_eq!(res.status(), status, "{path}");
        assert!(res.text().await.unwrap().contains("/assets/app.js"));
    }
    assert_eq!(server.text(&slug).await, "brut");
}

#[tokio::test]
async fn unused_documents_are_deleted_after_their_delay() {
    let day = Duration::from_secs(24 * 60 * 60);
    let dir = tempfile::tempdir().unwrap();
    let docs = || -> Vec<_> {
        let paths = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().path());
        paths.filter(|p| p.extension().is_some_and(|e| e == "enc")).collect()
    };
    let days = |path: &Path| path.metadata().unwrap().modified().unwrap().elapsed().unwrap().as_secs() / day.as_secs();
    let age = |path: &Path, days: u32| {
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(std::time::SystemTime::now() - day * days).unwrap();
    };

    let server = Server::start(dir.path(), &[]).await;
    let slug = server.create(json!({"content": "a"})).await;
    let file = docs().remove(0);
    assert_eq!(days(&file), 0);
    // One month instead of six: 152 days are already spent.
    let mut peer = Peer::new();
    let settings = peer.awareness.doc().get_or_insert_map("settings");
    settings.insert(&mut peer.awareness.doc().transact_mut(), "months", "1");
    let mut ws = peer.connect(&server, &slug).await;
    peer.run_until(&mut ws, |p| p.text() == "a").await;
    timeout(Duration::from_secs(5), async {
        while days(&file) != 152 {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    server.stop().await;

    // Reading is enough to start the delay again.
    age(&file, 182);
    let server = Server::start(dir.path(), &[]).await;
    assert_eq!(server.text(&slug).await, "a");
    assert_eq!(days(&file), 152);
    server.stop().await;

    age(&file, 184);
    let names = dir.path().join("names.json");
    std::fs::write(&names, "{}").unwrap();
    age(&names, 184);
    let server = Server::start(dir.path(), &[]).await;
    timeout(Duration::from_secs(5), async {
        while file.exists() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    let gone = reqwest::get(server.url(&format!("/api/docs/{slug}"))).await.unwrap();
    assert_eq!(gone.status(), StatusCode::NOT_FOUND);
    assert!(names.exists());
}

#[tokio::test]
async fn openapi_lists_every_route() {
    let dir = tempfile::tempdir().unwrap();
    let server = Server::start(dir.path(), &[]).await;
    let spec: Value =
        reqwest::get(server.url("/api/openapi.json")).await.unwrap().json().await.unwrap();
    let paths: Vec<_> = spec["paths"].as_object().unwrap().keys().collect();
    assert_eq!(paths.len(), 4, "{paths:?}");
    let ui = reqwest::get(server.url("/swagger/")).await.unwrap();
    assert_eq!(ui.status(), StatusCode::OK);
    assert!(ui.text().await.unwrap().contains("swagger"));
}

/// Sends a raw frame and returns the code the server closes the connection with.
async fn close_code(server: &Server, slug: &str, frame: Vec<u8>) -> u16 {
    let mut ws = Peer::new().connect(server, slug).await;
    ws.send(Frame::Binary(frame.into())).await.unwrap();
    timeout(Duration::from_secs(5), async {
        loop {
            if let Frame::Close(Some(close)) = ws.next().await.unwrap().unwrap() {
                return close.code.into();
            }
        }
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn hostile_messages_only_close_their_own_connection() {
    let dir = tempfile::tempdir().unwrap();
    let server = Server::start(dir.path(), &[]).await;
    let slug = server.create(json!({ "content": "safe" })).await;

    // Asks for the whole document 3000 times in one frame.
    assert_eq!(close_code(&server, &slug, [0, 0, 1, 0].repeat(3000)).await, 1007);

    // One update holding 200,000 lists nested in one another.
    let mut update = vec![1, 1, 1, 0, 8, 1, 2, b'z', b'z', 1];
    update.extend([117, 1].repeat(200_000));
    update.extend([127, 0]);
    let mut frame = vec![0, 2];
    let mut len = update.len();
    while len > 127 {
        frame.push((len % 128 + 128) as u8);
        len /= 128;
    }
    frame.push(len as u8);
    frame.extend(update);
    assert_eq!(close_code(&server, &slug, frame).await, 1007);

    assert_eq!(server.text(&slug).await, "safe");
    server.stop().await;
}

#[tokio::test]
async fn one_client_cannot_use_up_the_server() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    std::fs::create_dir(&data).unwrap();
    std::fs::set_permissions(&data, std::fs::Permissions::from_mode(0o755)).unwrap();
    let args = ["--max-conns-per-ip=1", "--creations-per-day=2", "--max-total-bytes=2000"];
    let server = Server::start(&data, &args).await;
    let slug = server.create(json!({ "content": "x".repeat(2000) })).await;
    assert_eq!(std::fs::metadata(&data).unwrap().permissions().mode() & 0o077, 0);
    let ws = Peer::new().connect(&server, &slug).await;
    let url = format!("ws://{}/{slug}", server.addr);
    assert!(connect_async(&url).await.is_err());
    drop(ws);
    timeout(Duration::from_secs(5), async {
        while connect_async(&url).await.is_err() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();

    let http = Client::new();
    let create = || http.post(server.url("/api/docs")).json(&json!({})).send();
    // The document alone is above the 2000 bytes.
    assert_eq!(create().await.unwrap().status(), StatusCode::INSUFFICIENT_STORAGE);
    let rename = || http.put(server.url("/api/me")).json(&json!({ "name": "Zoé" })).send();
    assert_eq!(rename().await.unwrap().status(), StatusCode::OK);
    assert_eq!(rename().await.unwrap().status(), StatusCode::TOO_MANY_REQUESTS);
    server.stop().await;
}

#[tokio::test]
async fn a_link_cannot_replace_the_remembered_identity() {
    let dir = tempfile::tempdir().unwrap();
    let server = Server::start(dir.path(), &[]).await;
    let me = reqwest::get(server.url("/api/me")).await.unwrap();
    assert!(me.headers().contains_key("set-cookie"));
    let link = server.url(&format!("/api/me?token={}", "a".repeat(32)));
    let me = reqwest::get(link).await.unwrap();
    assert!(!me.headers().contains_key("set-cookie"));
    assert_eq!(me.json::<Value>().await.unwrap()["token"], "a".repeat(32));
    server.stop().await;
}
