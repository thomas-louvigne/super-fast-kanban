# Éditer un document depuis son IDE

Chaque document est un texte partagé [Yjs](https://github.com/yjs/yjs). Pour l'ouvrir dans un IDE, il faut un
petit client qui relie ce texte au contenu de l'éditeur. Cet exemple utilise
[`yrs`](https://docs.rs/yrs), la version Rust de Yjs ; il n'existe pas encore de plugin prêt à installer.

## L'essentiel

| | |
|---|---|
| Adresse | le lien du document, avec `ws://` ou `wss://` : `ws://localhost:3000/abc1-def2-ghi3` |
| Protocole | celui de `y-websocket`, en messages binaires |
| Texte partagé | un `Y.Text` nommé `content` |

## Un client minimal

Il affiche le texte à chaque changement reçu, et ajoute à la fin du document chaque ligne tapée.

```toml
[dependencies]
futures-util = "0.3"
tokio = { version = "1", features = ["full"] }
tokio-tungstenite = { version = "0.30", features = ["rustls-tls-webpki-roots"] }
yrs = { version = "0.28", features = ["sync"] }
```

```rust
use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncBufReadExt, BufReader, stdin};
use tokio_tungstenite::{connect_async, tungstenite::Message as Frame};
use yrs::{
    Doc, GetString, OffsetKind, Options, ReadTxn, Text, Transact, Update,
    sync::{Message, SyncMessage},
    updates::{decoder::Decode, encoder::Encode},
};

fn frame(message: SyncMessage) -> Frame {
    Frame::Binary(Message::Sync(message).encode_v1().into())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let url = std::env::args().nth(1).ok_or("usage : client ws://localhost:3000/abc1-def2-ghi3")?;
    // La plupart des éditeurs comptent en UTF-16, alors que yrs compte en octets par défaut.
    let doc = Doc::with_options(Options { offset_kind: OffsetKind::Utf16, ..Default::default() });
    let text = doc.get_or_insert_text("content");
    let mut lines = BufReader::new(stdin()).lines();

    let (mut ws, _) = connect_async(url).await?;
    // Demande au serveur tout ce qui nous manque.
    let state = doc.transact().state_vector();
    ws.send(frame(SyncMessage::SyncStep1(state))).await?;

    loop {
        tokio::select! {
            // 1. Du serveur vers l'éditeur
            received = ws.next() => {
                let Some(received) = received else { return Ok(()) };
                let Frame::Binary(bytes) = received? else { continue };
                match Message::decode_v1(&bytes)? {
                    // Le serveur demande ce qui lui manque, dont les modifications faites hors ligne.
                    Message::Sync(SyncMessage::SyncStep1(state)) => {
                        let missing = doc.transact().encode_state_as_update_v1(&state);
                        ws.send(frame(SyncMessage::SyncStep2(missing))).await?;
                    }
                    Message::Sync(SyncMessage::SyncStep2(update) | SyncMessage::Update(update)) => {
                        doc.transact_mut().apply_update(Update::decode_v1(&update)?)?;
                        println!("---\n{}", text.get_string(&doc.transact()));
                    }
                    _ => {}
                }
            }
            // 2. De l'éditeur vers le serveur
            Ok(Some(line)) = lines.next_line() => {
                let update = {
                    let mut edit = doc.transact_mut();
                    let end = text.len(&edit);
                    text.insert(&mut edit, end, &format!("{line}\n"));
                    edit.encode_update_v1()
                };
                ws.send(frame(SyncMessage::Update(update))).await?;
            }
        }
    }
}
```

## L'adapter à son IDE

1. **Du serveur vers l'éditeur** : remplacer le `println!` par une modification du contenu de l'éditeur.
   `text.observe(…)` donne les seules parties changées, ce qui garde le curseur à sa place.
2. **De l'éditeur vers le serveur** : à chaque frappe, appeler `text.remove_range(…)` et `text.insert(…)` à
   l'endroit modifié. Ne jamais remplacer tout le texte : cela écraserait ce que les autres écrivent.
3. **Éviter la boucle** : ne pas renvoyer au serveur une modification qui vient de lui.
4. **Après une coupure** : se reconnecter en gardant le même `Doc`, et tout fusionne.

Pour un plugin écrit en JavaScript, comme ceux de VS Code, `yjs` et `y-websocket` font déjà la synchronisation :
voir [l'exemple du README](../README.fr.md#éditer-en-temps-réel).

> Le lien d'un document permet de le modifier : ne le mettez pas dans un dépôt public.
