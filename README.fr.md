<p align="center">
  <img src="web/logo.svg" alt="Un wombat masqué, cape déployée, un ruban à l'oreille" width="160">
</p>

<p align="center"><a href="README.md">English</a> · Français</p>

# Super-Fast-Kanban

**Un kanban à plusieurs, sans compte, dans un simple fichier texte.**

Créez un kanban, envoyez son lien : chacun le modifie en direct, depuis le kanban ou depuis le texte markdown.

![Le texte markdown et le kanban côte à côte, avec le curseur d'une autre personne dans le texte](docs/images/tableau-et-texte.png)

- **Le lien suffit.** Ni compte, ni mot de passe : chaque visiteur reçoit un nom, qu'il peut changer.
- **En direct.** Les modifications, les curseurs et les personnes présentes apparaissent aussitôt.
- **Deux vues, un seul fichier.** Le kanban se passe de markdown ; le texte reste lisible et modifiable à la main.
- **Même hors ligne.** Un kanban ouvert reste modifiable sans connexion, et tout fusionne à son retour.
- **Ouvert aux autres logiciels.** Protocole Yjs en WebSocket pour éditer en direct, API REST pour le reste.

> [!WARNING]
> Toute personne qui a le lien d'un kanban peut le lire **et le modifier**. Le projet est jeune : gardez une
> sauvegarde de ce qui compte.

## Essayer sur votre ordinateur

Pour le mettre en ligne pour votre équipe, voyez [Installer sur un serveur](#installer-sur-un-serveur).

Il faut [Rust](https://rustup.rs) 1.89 ou plus récent. Node n'est pas nécessaire.

```sh
git clone https://github.com/thomas-louvigne/super-fast-kanban.git
cd super-fast-kanban
cargo run --release
```

Ouvrez ensuite <http://127.0.0.1:3000> et créez un kanban ou un fichier markdown, ou collez le lien
d'un document existant.

## Le kanban

![Un kanban de trois colonnes avec des sous-tâches et les initiales des personnes assignées](docs/images/tableau.png)

- Glissez une carte pour la déplacer, double-cliquez pour l'ouvrir.
- Glissez une colonne par son titre pour changer l'ordre, ou passez par son menu « … ».
- Le menu « … » permet d'ajouter des sous-tâches, d'assigner la carte (<kbd>Tab</kbd> complète le nom) ou de la supprimer.
- L'icône à côté de votre nom, ou **Utilisateurs** dans le menu des préférences, liste les personnes du kanban, avec celles en ligne et leur nombre de cartes.

<img src="docs/images/mobile.png" width="300" alt="Le même kanban sur un écran de téléphone">

L'interface suit la langue du navigateur : allemand, chinois simplifié, espagnol, français, portugais, et
anglais pour toutes les autres. Le menu des préférences permet de choisir
le mode jour ou nuit (celui du système par défaut), un thème de couleurs (Solarized, Gruvbox, Nord ou Dracula)
et, pour le texte, les numéros de ligne et la coloration syntaxique : markdown, JSON, org-mode ou Java.

## Le format

```markdown
# Titre du kanban

## Une colonne

- [ ] une carte
      sa description, en retrait
- [x] une carte terminée @Zoé @[Jean Paul]
  - [ ] une sous-tâche
  - [x] une autre, terminée
```

Seul le titre d'une carte est obligatoire. Les `@noms` en fin de titre sont les personnes assignées.

**Limites actuelles**

- Les fichiers org-mode s'éditent en texte seulement, sans kanban.
- Si deux personnes déplacent la même carte au même instant, elle peut apparaître en double. Si l'une la
  modifie pendant que l'autre la déplace, la modification peut être perdue.

La suite est dans [TODO.org](TODO.org).

## Pour les développeurs

### API REST

Documentation interactive sur `/swagger`, description OpenAPI sur `/api/openapi.json`.

```sh
curl -X POST localhost:3000/api/docs -H 'content-type: application/json' \
  -d '{"content": "## À faire\n\n- [ ] première carte\n"}'
# → {"slug": "abc1-def2-ghi3", "url": "http://127.0.0.1:3000/abc1-def2-ghi3", ...}

curl localhost:3000/abc1-def2-ghi3    # le texte du kanban
```

| Route | Rôle |
|---|---|
| `POST /api/docs` | créer un document |
| `GET`, `PUT /api/docs/{slug}` | lire, remplacer le texte (`If-Match` évite d'écraser une version plus récente) |
| `PATCH /api/docs/{slug}` | remplacer un passage : `{"old": "…", "new": "…"}` |
| `GET`, `PUT /api/me` | son identité, changer de nom |
| `GET /{slug}` | page web dans un navigateur, texte brut avec `curl`, session temps réel en WebSocket |

### Assistants IA

**Donner le kanban à une IA**, dans le menu des préférences, copie le lien et l'adresse du mode d'emploi, `/llms.txt`, à coller dans un
assistant capable de lancer des commandes ou d'envoyer des requêtes, comme Claude Code. L'IA obtient le même accès
que toute personne qui a le lien, et le contenu du kanban est envoyé à son fournisseur.

### Éditer en temps réel

Le protocole est celui de `y-websocket`. Le texte partagé s'appelle **`content`** :

```js
const doc = new Y.Doc()
const provider = new WebsocketProvider('ws://localhost:3000', 'abc1-def2-ghi3', doc)
const text = doc.getText('content')
```

Pour écrire un client en Rust, ou un plugin pour votre IDE : [docs/ide.md](docs/ide.md).

- **Offline** : les modifications fusionnent à la reconnexion si le client a gardé son `Y.Doc`
  (par exemple avec `y-indexeddb`).
- **Identité** : chaque visiteur reçoit un nom, retenu par un cookie. Hors navigateur, garder le
  `token` de `/api/me` (ou l'en-tête `x-user-token` du WebSocket) et le renvoyer avec
  `Authorization: Bearer` ou `?token=`.
- **Présence** : le serveur ajoute `user.name` et `user.color` si le client ne les fournit pas.
- **Personnes du kanban** : la `Y.Map` partagée `people` (nom → couleur) retient qui l'a ouvert, hors du
  texte. L'interface propose ces noms pour assigner une carte.
- **Suppression** : `months` dans la `Y.Map` partagée `settings`, `"1"` ou `"3"`, remplace les 6 mois pendant
  lesquels un document inutilisé est conservé.

### Modifier le client web

La version compilée (`web/dist`) est versionnée : Node ne sert que pour changer `web/src`. Les traductions
sont dans `web/src/lang`, un fichier par langue ; en ajouter une demande aussi une ligne dans `web/src/i18n.js`.

```sh
cd web && npm install && npm run build && npm test
```

### Tests

```sh
cargo test
cd tests/compat && npm install && npm test   # vrai client y-websocket, serveur déjà lancé (45 s)
```

## Installer sur un serveur

Il vous faut un serveur, et un nom de domaine qui pointe vers lui (un enregistrement DNS `A` avec son adresse IP). Les
ports 80 et 443 doivent être accessibles depuis Internet : le certificat HTTPS est obtenu et renouvelé automatiquement.

| Votre situation | Méthode |
|---|---|
| Vous utilisez déjà Docker, ou voulez le plus rapide | [A. Docker](#a-docker) |
| Un serveur Debian 13 neuf, à sécuriser et à partager entre plusieurs applications | [B. Debian sans Docker](#b-debian-sans-docker) |
| Vous avez déjà un serveur web (nginx, Caddy…) | [C. Derrière votre serveur web](#c-derrière-votre-serveur-web) |

### A. Docker

**Sur le serveur**, avec git et Docker installés et rien d'autre sur les ports 80 et 443 :

```sh
git clone https://github.com/thomas-louvigne/super-fast-kanban.git
cd super-fast-kanban
echo "DOMAIN=kanban.monsite.com" > .env    # votre domaine
docker compose up -d --build               # la première compilation prend quelques minutes
```

Ouvrez `https://kanban.monsite.com` : c'est prêt. Sinon, regardez `docker compose logs`.

- **Mettre à jour** : `git pull && docker compose up -d --build`
- **Sauvegarder** : `docker compose cp kanban:/data ./backup`, puis copiez ce dossier sur une autre machine.
- **Changer un réglage** : ajoutez-le sous `environment` dans `compose.yml`, puis lancez `docker compose up -d`.

> [!CAUTION]
> `docker compose down -v` supprime tous les kanbans. Sans `-v`, ils sont conservés.

### B. Debian sans Docker

Tout se lance **depuis votre ordinateur**, avec git et SSH. Vous déployez ensuite avec `git push` : le serveur compile
la nouvelle version et l'installe.

1. Vérifiez que vous vous connectez avec une clé SSH, sans le mot de passe du serveur. Sinon, lancez
   `ssh-copy-id debian@SERVEUR`.

   ```sh
   ssh debian@SERVEUR
   ```

   Si votre hébergeur vous a donné un autre utilisateur, comme `root`, mettez-le partout à la place de `debian`.

2. Récupérez le code :

   ```sh
   git clone https://github.com/thomas-louvigne/super-fast-kanban.git
   cd super-fast-kanban
   ```

3. Sécurisez le serveur, une seule fois. Cette étape refuse les mots de passe SSH, ferme tous les ports sauf SSH et web,
   installe le serveur web [Caddy](https://caddyserver.com) et active les mises à jour de sécurité automatiques, qui
   peuvent redémarrer le serveur à 4 h.

   ```sh
   ssh debian@SERVEUR sudo bash -s < deploy/setup.sh
   ```

   Avant de fermer votre session, vérifiez que vous pouvez en ouvrir une autre.

4. Préparez le déploiement par git, une seule fois, avec votre domaine :

   ```sh
   ssh debian@SERVEUR sudo bash -s kanban.monsite.com < deploy/git-setup.sh
   git remote add vps debian@SERVEUR:/srv/git/super-fast-kanban.git
   ```

5. Déployez :

   ```sh
   git push vps main
   ```

   La première fois prend plusieurs minutes. La fin doit afficher `https://kanban.monsite.com is up to date.` Le
   certificat HTTPS peut demander quelques secondes de plus.

Si la nouvelle version ne compile pas ou ne démarre pas, le push est refusé et l'ancienne reste en ligne. Pour tout
autre problème, regardez `ssh debian@SERVEUR sudo journalctl -u super-fast-kanban -u caddy`.

- **Mettre à jour** : `git pull`, puis `git push vps main`.
- **Sauvegarder** : `ssh debian@SERVEUR sudo tar -C /var/lib/private -cz super-fast-kanban > backup.tar.gz`
- **Changer un réglage** : ajoutez une ligne `Environment=` dans `deploy/super-fast-kanban.service`, committez, puis
  `git push vps main`.
- **Ajouter une autre application** : faites-la écouter sur un autre port de `127.0.0.1`, et décrivez son domaine dans un
  nouveau fichier `/etc/caddy/sites/*.caddy`.

### C. Derrière votre serveur web

Compilez avec `cargo build --release`, puis lancez `target/release/super-fast-kanban` comme service :

```sh
super-fast-kanban --data-dir /var/lib/super-fast-kanban --public-url https://kanban.monsite.com --trust-proxy
```

Il écoute sur `127.0.0.1:3000`. Votre serveur web doit gérer le HTTPS, laisser passer les WebSockets et ajouter
l'adresse du visiteur à `X-Forwarded-For`.

### Réglages

| Option | Variable | Défaut | Rôle |
|---|---|---|---|
| `--bind` | `FK_BIND` | `127.0.0.1:3000` | adresse d'écoute |
| `--data-dir` | `FK_DATA_DIR` | `data` | dossier des kanbans |
| `--public-url` | `FK_PUBLIC_URL` | `http://<bind>` | adresse publique, utilisée dans les liens |
| `--trust-proxy` | `FK_TRUST_PROXY` | non | lire l'IP dans `X-Forwarded-For` ; seulement derrière un proxy |
| `--max-total-bytes` | `FK_MAX_TOTAL_BYTES` | 10 Gio | taille du dossier au-delà de laquelle on ne peut plus créer de kanban |
| `--max-conns-per-ip` | `FK_MAX_CONNS_PER_IP` | 100 | connexions simultanées par IP ; à augmenter pour une grande équipe derrière une même IP |
| `--creations-per-day` | `FK_CREATIONS_PER_DAY` | 200 | créations de kanbans et changements de nom, par jour et par IP |

`--help` donne aussi les autres limites de débit, de taille et de connexions. Les kanbans existants restent
modifiables quand le plafond est atteint : gardez de la marge sur le disque.

**Données.** Rien n'est stocké en clair. Chaque document est un fichier chiffré dans `data/`, enregistré toutes
les 2 secondes ; son nom et sa clé sont dérivés du lien, qui n'est jamais écrit sur le disque. Les noms
personnalisés sont chiffrés de la même façon, avec le jeton de chaque visiteur.

- **Un document que personne n'ouvre pendant 6 mois est supprimé définitivement.** Ses préférences permettent de
  réduire ce délai à 3 mois ou 1 mois, pour tous ceux qui ont le lien. L'ouvrir, même sans le modifier, relance le délai.
- **Un lien perdu est irrécupérable**, même pour l'administrateur du serveur : gardez les liens importants.
- Le serveur voit le texte en mémoire tant qu'un document est ouvert : ce n'est pas du chiffrement de bout en bout.
- Les liens figurent dans les URL : **désactivez le journal d'accès de votre reverse proxy**, ou retirez-en les chemins.
- Les fichiers des versions précédentes sont chiffrés, et les originaux en clair supprimés, au premier démarrage.
  Sauvegardez `data/` avant, puis supprimez cette sauvegarde : elle est en clair. Les copies `.bak` ne sont pas
  converties ; le journal en donne le nombre.

## Construit avec

[axum](https://github.com/tokio-rs/axum), [yrs](https://github.com/y-crdt/y-crdt), [Yjs](https://yjs.dev) et [CodeMirror](https://codemirror.net).
