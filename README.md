# fast-kanban

Serveur d'édition collaborative de fichiers markdown et org-mode (axum + yrs).

```sh
cargo run --release              # http://127.0.0.1:3000, données dans ./data
cargo run --release -- --help    # toutes les options (aussi en variables FK_*)
```

Ouvrir cette adresse pour créer un tableau. La documentation de l'API est sur `/swagger`, sa description OpenAPI sur `/api/openapi.json`.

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
| `GET /{slug}` | page web dans un navigateur, texte brut avec `curl`, session temps réel en WebSocket |

## Le kanban

```markdown
# Titre du tableau

## Une colonne

- [ ] une carte
      sa description, en retrait
- [x] une carte terminée @Zoé @[Jean Paul]
  - [ ] une sous-tâche
  - [x] une autre, terminée
```

Les `@noms` en fin de titre sont les personnes assignées. Ceux proposés en complétion sont les personnes
passées sur ce tableau, retenues dans la `Y.Map` partagée `people` (nom → couleur), hors du texte.

Le tableau et le texte sont deux vues du même fichier ; tout se modifie depuis l'une ou l'autre,
sauf l'ordre des colonnes, qui se change dans le texte. Les fichiers org-mode s'éditent en texte
seulement pour l'instant. Si deux personnes déplacent la même carte au même instant, elle peut
apparaître en double ; si l'une la modifie pendant que l'autre la déplace, la modification peut
être perdue.

## Modifier le client web

L'interface est en anglais, ou en français si c'est la langue du navigateur. Les traductions sont dans
`web/src/i18n.js`.

Le résultat de la compilation (`web/dist`) est versionné : Node ne sert que pour changer `web/src`.

```sh
cd web && npm install && npm run build && npm test
```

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
