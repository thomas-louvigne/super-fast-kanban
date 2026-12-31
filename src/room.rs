//! A live document shared by its connected clients.

use crate::{
    crypt::Key,
    decode,
    slug::Slug,
    store::{Format, Store},
    users::User,
};
use axum::body::Bytes;
use similar::{ChangeTag, TextDiff};
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::broadcast;
use yrs::{
    ClientID, Doc, GetString, Map, OffsetKind, Options, ReadTxn, StateVector, Text, TextRef, Transact,
    TransactionMut, Update,
    sync::{AwarenessUpdate, Message, SyncMessage, awareness::AwarenessUpdateEntry},
    updates::{decoder::Decode, encoder::Encode},
};

/// Name of the shared `Y.Text` clients must edit.
pub const TEXT_NAME: &str = "content";
/// Name of the shared `Y.Map` of settings. Its `months`, "1" or "3", shortens the
/// time an unused document is kept.
const SETTINGS_NAME: &str = "settings";
const MAX_PRESENCES: usize = 1024;
const MAX_PRESENCES_PER_CONN: usize = 8;
const MAX_PRESENCE_BYTES: usize = 4 * 1024;

#[derive(Debug, PartialEq)]
pub enum RoomError {
    /// A thread panicked while editing: memory is unreliable, reload from disk.
    Broken,
    BadUpdate,
    TooLarge,
    /// The text changed since the version the caller based its edit on.
    Conflict,
    /// The passage to replace is not in the text.
    Missing,
    /// The passage to replace is in the text several times.
    Ambiguous,
}

#[derive(Clone)]
pub struct Broadcast {
    /// Connection that caused the message, which must not receive it back.
    pub from: Option<u64>,
    pub bytes: Bytes,
}

struct Presence {
    clock: u32,
    /// `None` once offline. The clock is kept so stale echoes don't revive it.
    state: Option<Arc<str>>,
    conn: u64,
}

struct Inner {
    doc: Doc,
    text: TextRef,
    presences: HashMap<ClientID, Presence>,
    /// Upper bound of the encoded state size, corrected on each full encoding.
    size: usize,
}

pub struct Room {
    pub slug: Slug,
    pub format: Format,
    key: Key,
    inner: Mutex<Inner>,
    tx: broadcast::Sender<Broadcast>,
    dirty: Arc<AtomicBool>,
    saving: tokio::sync::Mutex<()>,
    max_state: usize,
}

impl Room {
    /// Blocking: reads the disk.
    pub fn load(
        store: &Store,
        slug: &Slug,
        key: Key,
        max_state: usize,
    ) -> anyhow::Result<Option<Self>> {
        let Some((format, state)) = store.load(&key)? else {
            return Ok(None);
        };
        let (doc, text) = new_doc();
        doc.transact_mut().apply_update(Update::decode_v1(&state)?)?;

        let (tx, _) = broadcast::channel(256);
        let dirty = Arc::new(AtomicBool::new(false));
        doc.observe_update_v1("room", {
            let (tx, dirty) = (tx.clone(), dirty.clone());
            move |txn, event| {
                dirty.store(true, Ordering::SeqCst);
                let from = txn
                    .origin()
                    .and_then(|o| o.as_ref().try_into().ok())
                    .map(u64::from_be_bytes);
                let msg = Message::Sync(SyncMessage::Update(event.update.clone()));
                // Fails only when nobody is connected.
                let _ = tx.send(Broadcast { from, bytes: msg.encode_v1().into() });
            }
        })?;
        Ok(Some(Room {
            slug: slug.clone(),
            format,
            key,
            inner: Mutex::new(Inner { doc, text, presences: HashMap::new(), size: state.len() }),
            tx,
            dirty,
            saving: Default::default(),
            max_state,
        }))
    }

    fn lock(&self) -> Result<MutexGuard<'_, Inner>, RoomError> {
        self.inner.lock().map_err(|_| RoomError::Broken)
    }

    pub fn is_broken(&self) -> bool {
        self.inner.is_poisoned()
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty.load(Ordering::SeqCst)
    }

    pub fn connections(&self) -> usize {
        self.tx.receiver_count()
    }

    /// Subscribes to changes and returns the messages opening the session.
    pub fn join(&self) -> Result<(broadcast::Receiver<Broadcast>, Vec<Bytes>), RoomError> {
        let inner = self.lock()?;
        let rx = self.tx.subscribe();
        let sv = inner.doc.transact().state_vector();
        let clients = inner
            .presences
            .iter()
            .filter_map(|(&id, p)| Some((id, entry(p.clock, Some(p.state.clone()?)))))
            .collect();
        let hello = [
            Message::Sync(SyncMessage::SyncStep1(sv)),
            Message::Awareness(AwarenessUpdate { clients }),
        ];
        Ok((rx, hello.iter().map(|m| m.encode_v1().into()).collect()))
    }

    /// Marks offline every presence announced by a connection.
    pub fn leave(&self, conn: u64) {
        let Ok(mut inner) = self.lock() else { return };
        let mut clients = HashMap::new();
        for (&id, p) in inner.presences.iter_mut() {
            if p.conn == conn && p.state.take().is_some() {
                p.clock = p.clock.saturating_add(1);
                clients.insert(id, entry(p.clock, None));
            }
        }
        self.send_presences(None, clients);
    }

    /// Handles a client message, returning the direct reply if there is one.
    pub fn handle(&self, conn: u64, user: &User, msg: Message) -> Result<Option<Bytes>, RoomError> {
        match msg {
            Message::Sync(SyncMessage::SyncStep1(sv)) => {
                let update = self.lock()?.doc.transact().encode_state_as_update_v1(&sv);
                Ok(Some(Message::Sync(SyncMessage::SyncStep2(update)).encode_v1().into()))
            }
            Message::Sync(SyncMessage::SyncStep2(u) | SyncMessage::Update(u)) => {
                self.apply(conn, &u).map(|_| None)
            }
            Message::Awareness(update) => self.update_presences(conn, user, update).map(|_| None),
            Message::AwarenessQuery | Message::Auth(_) | Message::Custom(..) => Ok(None),
        }
    }

    fn apply(&self, conn: u64, bytes: &[u8]) -> Result<(), RoomError> {
        let update = decode::update(bytes)?;
        let mut inner = self.lock()?;
        // Pure deletions always pass, otherwise a full document could not be trimmed.
        if !update.state_vector().is_empty() && inner.size + bytes.len() > self.max_state {
            inner.size = encode(&inner.doc).len();
            if inner.size + bytes.len() > self.max_state {
                return Err(RoomError::TooLarge);
            }
        }
        inner.size += bytes.len();
        inner
            .doc
            .transact_mut_with(conn)
            .apply_update(update)
            .map_err(|_| RoomError::BadUpdate)
    }

    fn update_presences(
        &self,
        conn: u64,
        user: &User,
        update: AwarenessUpdate,
    ) -> Result<(), RoomError> {
        let mut inner = self.lock()?;
        let mut changed = HashMap::new();
        for (id, new) in update.clients {
            let old = inner.presences.get(&id);
            let offline = &*new.json == "null";
            // Same rule as y-protocols: at equal clocks, only going offline wins.
            // Clients echo each other's presence, so most entries stop here.
            let newer = old.is_none_or(|old| {
                new.clock > old.clock
                    || (new.clock == old.clock && offline && old.state.is_some())
            });
            if !newer || new.json.len() > MAX_PRESENCE_BYTES || (offline && old.is_none()) {
                continue;
            }
            if old.is_none() && inner.presences.len() >= MAX_PRESENCES {
                inner.presences.retain(|_, p| p.state.is_some());
                if inner.presences.len() >= MAX_PRESENCES {
                    continue;
                }
            }
            let own = |p: &&Presence| p.conn == conn && p.state.is_some();
            if inner.presences.get(&id).filter(own).is_none()
                && inner.presences.values().filter(own).count() >= MAX_PRESENCES_PER_CONN
            {
                continue;
            }
            let state = if offline {
                None
            } else {
                match with_user(&new.json, user) {
                    Some(state) => Some(state),
                    None => continue,
                }
            };
            changed.insert(id, entry(new.clock, state.clone()));
            inner.presences.insert(id, Presence { clock: new.clock, state, conn });
        }
        self.send_presences(Some(conn), changed);
        Ok(())
    }

    fn send_presences(&self, from: Option<u64>, clients: HashMap<ClientID, AwarenessUpdateEntry>) {
        if !clients.is_empty() {
            let msg = Message::Awareness(AwarenessUpdate { clients });
            let _ = self.tx.send(Broadcast { from, bytes: msg.encode_v1().into() });
        }
    }

    pub fn text(&self) -> Result<String, RoomError> {
        let inner = self.lock()?;
        Ok(inner.text.get_string(&inner.doc.transact()))
    }

    /// Replaces the text by what `change` makes of it, touching only what differs
    /// so that cursors and concurrent edits elsewhere are preserved.
    pub fn edit(
        &self,
        change: impl FnOnce(&str) -> Result<String, RoomError>,
    ) -> Result<(), RoomError> {
        let mut inner = self.lock()?;
        let current = inner.text.get_string(&inner.doc.transact());
        let new = change(&current)?;
        if inner.size + new.len() > self.max_state {
            inner.size = encode(&inner.doc).len();
            if inner.size + new.len() > self.max_state && new.len() > current.len() {
                return Err(RoomError::TooLarge);
            }
        }
        inner.size += new.len();
        let Inner { doc, text, .. } = &*inner;
        replace_text(text, &mut doc.transact_mut(), &new);
        Ok(())
    }

    /// Postpones the deletion of the document. Blocking: writes to the disk.
    pub fn touch(&self, store: &Store) {
        let Ok(inner) = self.lock() else { return };
        let settings = inner.doc.get_or_insert_map(SETTINGS_NAME);
        let txn = inner.doc.transact();
        let months = settings.get(&txn, "months").map(|months| months.to_string(&txn));
        if let Err(e) = store.touch(&self.key, months.as_deref()) {
            tracing::error!("cannot postpone the deletion of a document: {e}");
        }
    }

    /// Writes pending changes to disk. Runs as its own task so that a cancelled
    /// request cannot leave two writers on the same file.
    pub async fn persist(self: Arc<Self>, store: Arc<Store>) -> anyhow::Result<()> {
        tokio::spawn(async move {
            let _saving = self.saving.lock().await;
            if !self.dirty.swap(false, Ordering::SeqCst) {
                return Ok(());
            }
            let room = self.clone();
            let saved = tokio::task::spawn_blocking(move || {
                let state = {
                    let mut inner = room.lock().map_err(|e| anyhow::anyhow!("{e:?}"))?;
                    let state = encode(&inner.doc);
                    inner.size = state.len();
                    state
                };
                store.save(&room.key, room.format, &state)?;
                room.touch(&store);
                anyhow::Ok(())
            })
            .await
            .map_err(anyhow::Error::from)
            .flatten();
            if saved.is_err() {
                self.dirty.store(true, Ordering::SeqCst);
            }
            saved
        })
        .await?
    }
}

fn new_doc() -> (Doc, TextRef) {
    let doc = Doc::with_options(Options { offset_kind: OffsetKind::Utf16, ..Options::default() });
    let text = doc.get_or_insert_text(TEXT_NAME);
    (doc, text)
}

fn encode(doc: &Doc) -> Vec<u8> {
    doc.transact().encode_state_as_update_v1(&StateVector::default())
}

/// The state of a new document. To be saved at once: importing a text twice would
/// duplicate it for clients which already synced the first import.
pub fn state_of(content: &str) -> Vec<u8> {
    let (doc, text) = new_doc();
    text.insert(&mut doc.transact_mut(), 0, content);
    encode(&doc)
}

pub fn text_of(state: &[u8]) -> anyhow::Result<String> {
    let (doc, text) = new_doc();
    doc.transact_mut().apply_update(Update::decode_v1(state)?)?;
    Ok(text.get_string(&doc.transact()))
}

/// Replaces the only occurrence of `old`.
pub fn replace_passage(text: &str, old: &str, new: &str) -> Result<String, RoomError> {
    let at = text.find(old).ok_or(RoomError::Missing)?;
    // Unlike `matches`, also sees occurrences that overlap.
    if text.rfind(old) != Some(at) {
        return Err(RoomError::Ambiguous);
    }
    Ok([&text[..at], new, &text[at + old.len()..]].concat())
}

fn entry(clock: u32, state: Option<Arc<str>>) -> AwarenessUpdateEntry {
    AwarenessUpdateEntry { clock, json: state.unwrap_or_else(|| "null".into()) }
}

/// Adds the server-side name and color when the client did not announce any,
/// under the `user` key that Yjs editor bindings display.
fn with_user(json: &str, user: &User) -> Option<Arc<str>> {
    let mut state: serde_json::Value = serde_json::from_str(json).ok()?;
    let fields = state
        .as_object_mut()?
        .entry("user")
        .or_insert_with(|| serde_json::json!({}));
    if let Some(fields) = fields.as_object_mut() {
        // Editors paste colors into style attributes: let nothing else through.
        fields.retain(|key, value| {
            let hex = |s: &str| s.strip_prefix('#').is_some_and(|h| h.bytes().all(|b| b.is_ascii_hexdigit()));
            !matches!(key.as_str(), "color" | "colorLight") || value.as_str().is_some_and(hex)
        });
        fields.entry("name").or_insert_with(|| user.name.clone().into());
        fields.entry("color").or_insert_with(|| user.color.clone().into());
    }
    Some(state.to_string().into())
}

fn len16(s: &str) -> u32 {
    s.encode_utf16().count() as u32
}

fn replace_text(text: &TextRef, txn: &mut TransactionMut, new: &str) {
    let old = text.get_string(txn);
    if text.len(txn) != len16(&old) {
        // Embedded objects shift offsets: a diff on the plain string would miss.
        let len = text.len(txn);
        text.remove_range(txn, 0, len);
        text.insert(txn, 0, new);
        return;
    }
    let diff = TextDiff::configure()
        .timeout(Duration::from_millis(200))
        .diff_lines(old.as_str(), new);
    let (mut pos, mut removed, mut added) = (0, String::new(), String::new());
    for change in diff.iter_all_changes() {
        match change.tag() {
            ChangeTag::Delete => removed.push_str(change.value()),
            ChangeTag::Insert => added.push_str(change.value()),
            ChangeTag::Equal => {
                pos = replace_hunk(text, txn, pos, &removed, &added) + len16(change.value());
                removed.clear();
                added.clear();
            }
        }
    }
    replace_hunk(text, txn, pos, &removed, &added);
}

/// Replaces `old` by `new` at `pos`, keeping their common prefix and suffix.
/// Returns the position following the hunk.
fn replace_hunk(text: &TextRef, txn: &mut TransactionMut, pos: u32, old: &str, new: &str) -> u32 {
    let common = |a: &mut dyn Iterator<Item = (char, char)>| -> usize {
        a.take_while(|(x, y)| x == y).map(|(x, _)| x.len_utf8()).sum()
    };
    let prefix = common(&mut old.chars().zip(new.chars()));
    let (old_rest, new_rest) = (&old[prefix..], &new[prefix..]);
    let suffix = common(&mut old_rest.chars().rev().zip(new_rest.chars().rev()));
    let removed = &old_rest[..old_rest.len() - suffix];
    let added = &new_rest[..new_rest.len() - suffix];
    let at = pos + len16(&old[..prefix]);
    if !removed.is_empty() {
        text.remove_range(txn, at, len16(removed));
    }
    if !added.is_empty() {
        text.insert(txn, at, added);
    }
    pos + len16(new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_unambiguous_passage_is_replaced() {
        assert_eq!(replace_passage("é 🎉 b", "🎉", "").unwrap(), "é  b");
        assert_eq!(replace_passage("a", "b", "c"), Err(RoomError::Missing));
        assert_eq!(replace_passage("aaa", "aa", "c"), Err(RoomError::Ambiguous));
        assert_eq!(replace_passage("a", "", "c"), Err(RoomError::Ambiguous));
        assert_eq!(replace_passage("", "", "c").unwrap(), "c");
    }

    #[test]
    fn replace_text_handles_unicode_and_moves() {
        let samples = [
            "", "a", "# Titre\n\n- [ ] été 🎉\n- [ ] b\n", "# Titre\n\n- [x] été 🎊\n- [ ] b\n- c",
            "- c\n# Titre\n", "🎉🎊", "🎊🎉\r\n", "aaa", "aa",
        ];
        for old in samples {
            for new in samples {
                let (doc, text) = new_doc();
                let mut txn = doc.transact_mut();
                replace_text(&text, &mut txn, old);
                replace_text(&text, &mut txn, new);
                assert_eq!(text.get_string(&txn), new, "from {old:?}");
            }
        }
    }
}
