# fast-kanban

Serveur d'édition collaborative de fichiers markdown et org-mode (axum + yrs).

```sh
cargo run --release              # http://127.0.0.1:3000, données dans ./data
cargo run --release -- --help    # toutes les options (aussi en variables FK_*)
```

La documentation de l'API est sur `/swagger`, sa description OpenAPI sur `/api/openapi.json`.

## Utilisation

```sh
curl -X POST localhost:3000/api/docs -H 'content-type: application/json' \
  -d '{"format": "md", "content": "## À faire\n\n- [ ] première carte\n"}'
# → {"slug": "abc1-def2-ghi3", "url": "http://127.0.0.1:3000/abc1-def2-ghi3", ...}
```

Toute personne qui a le lien peut lire et modifier le document.

| Route | Rôle |
|---|---|
| `POST /api/docs` | créer un document |
| `GET`, `PUT /api/docs/{slug}` | lire, remplacer le texte (`If-Match` évite d'écraser une version plus récente) |
| `GET`, `PUT /api/me` | son identité, changer de nom |
| `GET /{slug}` | texte brut, ou session temps réel en WebSocket |

## Éditer en temps réel

Le protocole est celui de `y-websocket`. Le texte partagé s'appelle **`content`** :

```js
const doc = new Y.Doc()
const provider = new WebsocketProvider('ws://localhost:3000', 'abc1-def2-ghi3', doc)
const text = doc.getText('content')
```

- **Offline** : les modifications fusionnent à la reconnexion si le client a gardé son `Y.Doc`
  (par exemple avec `y-indexeddb`).
- **Identité** : chaque visiteur reçoit un nom, retenu par un cookie. Hors navigateur, garder le
  `token` de `/api/me` (ou l'en-tête `x-user-token` du WebSocket) et le renvoyer avec
  `Authorization: Bearer` ou `?token=`.
- **Présence** : le serveur ajoute `user.name` et `user.color` si le client ne les fournit pas.

## Données

Pour chaque document, `data/` contient le texte (`.md` ou `.org`) et l'état collaboratif (`.yrs`),
enregistrés toutes les 2 secondes. Le `.yrs` fait référence : si le texte a été modifié hors du
serveur, il est copié en `.bak` puis réécrit au chargement suivant. La fusion viendra plus tard.

## Mise en ligne

Placer un reverse proxy TLS devant, puis lancer avec `--public-url https://monsite.com --trust-proxy`.
Les débits, tailles et connexions sont limités, mais pas le nombre total de documents : surveiller
l'espace disque.

## Tests

```sh
cargo test
cd tests/compat && npm install && npm test   # vrai client y-websocket, serveur déjà lancé (45 s)
```
