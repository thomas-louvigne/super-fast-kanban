<p align="center">
  <img src="web/logo.svg" alt="A masked wombat, cape flying, with a ribbon on one ear" width="160">
</p>

<p align="center">English · <a href="README.fr.md">Français</a></p>

# Super-Fast-Kanban

**A shared kanban, with no account, in a plain text file.**

Create a kanban and send its link: everyone edits it live, from the board or from the markdown text.

![The markdown text and the kanban side by side, with another person's cursor in the text](docs/images/tableau-et-texte.png)

- **The link is enough.** No account, no password: each visitor is given a name, which they can change.
- **Live.** Edits, cursors and the people present show up immediately.
- **Two views, one file.** You can use the kanban without knowing markdown; the text stays readable and editable by hand.
- **Even offline.** An open kanban can still be edited without a connection, and everything merges when it returns.
- **Open to other software.** Yjs protocol over WebSocket for live editing, REST API for everything else.

> [!WARNING]
> Anyone who has a kanban's link can read it **and edit it**. The project is young: keep a backup of
> anything that matters.

## Try it on your computer

To put it online for your team, see [Install it on a server](#install-it-on-a-server).

You need [Rust](https://rustup.rs) 1.89 or later. Node is not required.

```sh
git clone https://github.com/thomas-louvigne/super-fast-kanban.git
cd super-fast-kanban
cargo run --release
```

Then open <http://127.0.0.1:3000> and create a kanban or a markdown file, or paste the link of an
existing document.

## The kanban

![A three-column kanban with subtasks and the initials of the people assigned](docs/images/tableau.png)

- Drag a card to move it, double-click it to open it.
- Drag a column by its title to reorder it, or use its "…" menu.
- The "…" menu lets you add subtasks, assign the card (<kbd>Tab</kbd> completes the name) or delete it.
- The people icon next to your name, or **Users** in the preferences menu, lists the people on the kanban, showing who is online and how many cards each one has.

<img src="docs/images/mobile.png" width="300" alt="The same kanban on a phone screen">

The interface follows the browser's language: French, German, Portuguese, Simplified Chinese, Spanish, and
English for all others. The preferences menu lets you choose
day or night mode (the system's by default), a color theme (Solarized, Gruvbox, Nord or Dracula)
and, for the text, line numbers and syntax highlighting: markdown, JSON, org-mode or Java.

## The format

```markdown
# Kanban title

## A column

- [ ] a card
      its description, indented
- [x] a finished card @Zoé @[Jean Paul]
  - [ ] a subtask
  - [x] another one, finished
```

Only a card's title is required. The `@names` at the end of the title are the people assigned.

**Current limitations**

- Org-mode files can only be edited as text, without a kanban.
- If two people move the same card at the same moment, it may appear twice. If one person edits it while
  another moves it, the edit may be lost.

What comes next is in [TODO.org](TODO.org).

## For developers

### REST API

Interactive documentation at `/swagger`, OpenAPI description at `/api/openapi.json`.

```sh
curl -X POST localhost:3000/api/docs -H 'content-type: application/json' \
  -d '{"content": "## To do\n\n- [ ] first card\n"}'
# → {"slug": "abc1-def2-ghi3", "url": "http://127.0.0.1:3000/abc1-def2-ghi3", ...}

curl localhost:3000/abc1-def2-ghi3    # the kanban's text
```

| Route | Purpose |
|---|---|
| `POST /api/docs` | create a document |
| `GET`, `PUT /api/docs/{slug}` | read or replace the text (`If-Match` avoids overwriting a newer version) |
| `PATCH /api/docs/{slug}` | replace one passage: `{"old": "…", "new": "…"}` |
| `GET`, `PUT /api/me` | your identity, change your name |
| `GET /{slug}` | web page in a browser, plain text with `curl`, real-time session over WebSocket |

### AI assistants

**Give the kanban to an AI**, in the preferences menu, copies the link and the address of the instructions, `/llms.txt`, to
paste into an assistant that can run commands or send requests, such as Claude Code. The AI gets the same access as
anyone who has the link, and the kanban's content is sent to its provider.

### Real-time editing

The protocol is that of `y-websocket`. The shared text is named **`content`**:

```js
const doc = new Y.Doc()
const provider = new WebsocketProvider('ws://localhost:3000', 'abc1-def2-ghi3', doc)
const text = doc.getText('content')
```

To write a client in Rust, or a plugin for your IDE: [docs/ide.md](docs/ide.md) (in French).

- **Offline**: edits merge on reconnection if the client has kept its `Y.Doc`
  (for example with `y-indexeddb`).
- **Identity**: each visitor is given a name, remembered by a cookie. Outside a browser, keep the
  `token` from `/api/me` (or the WebSocket's `x-user-token` header) and send it back with
  `Authorization: Bearer` or `?token=`.
- **Presence**: the server adds `user.name` and `user.color` if the client does not provide them.
- **People on the kanban**: the shared `Y.Map` `people` (name → color) records who has opened it, outside
  the text. The interface suggests these names when assigning a card.
- **Deletion**: `months` in the shared `Y.Map` `settings`, `"1"` or `"3"`, replaces the 6 months an unused document
  is kept.

### Changing the web client

The built version (`web/dist`) is committed: Node is only needed to change `web/src`. Translations
are in `web/src/lang`, one file per language; adding one also takes a line in `web/src/i18n.js`.

```sh
cd web && npm install && npm run build && npm test
```

### Tests

```sh
cargo test
cd tests/compat && npm install && npm test   # real y-websocket client, server already running (45 s)
```

## Install it on a server

You need a server, and a domain name pointing to it (a DNS `A` record with its IP address). Ports 80 and 443 must be
reachable from the internet: the HTTPS certificate is obtained and renewed automatically.

| Your situation | Method |
|---|---|
| You already use Docker, or want the quickest way | [A. Docker](#a-docker) |
| A new Debian 13 server, to secure and share between several applications | [B. Debian without Docker](#b-debian-without-docker) |
| You already have a web server (nginx, Caddy…) | [C. Behind your own web server](#c-behind-your-own-web-server) |

### A. Docker

**On the server**, with git and Docker installed and nothing else using ports 80 and 443:

```sh
git clone https://github.com/thomas-louvigne/super-fast-kanban.git
cd super-fast-kanban
echo "DOMAIN=kanban.example.com" > .env    # your domain
docker compose up -d --build               # the first build takes a few minutes
```

Open `https://kanban.example.com`: it's ready. If it isn't, look at `docker compose logs`.

- **Update**: `git pull && docker compose up -d --build`
- **Back up**: `docker compose cp kanban:/data ./backup`, then copy that folder to another machine.
- **Change a setting**: add it under `environment` in `compose.yml`, then run `docker compose up -d`.

> [!CAUTION]
> `docker compose down -v` deletes every kanban. Without `-v`, they are kept.

### B. Debian without Docker

Everything is run **from your computer**, with git and SSH. You then deploy with `git push`: the server compiles the
new version and installs it.

1. Check that you can log in with an SSH key, not a password. If you can't, run `ssh-copy-id debian@SERVER`.

   ```sh
   ssh debian@SERVER
   ```

   If your host gave you another user, such as `root`, use it instead of `debian` everywhere.

2. Get the code:

   ```sh
   git clone https://github.com/thomas-louvigne/super-fast-kanban.git
   cd super-fast-kanban
   ```

3. Secure the server, once. This refuses SSH passwords, closes every port but SSH and web, installs the
   [Caddy](https://caddyserver.com) web server and turns on automatic security updates, which may restart the server
   at 4 a.m.

   ```sh
   ssh debian@SERVER sudo bash -s < deploy/setup.sh
   ```

   Before closing your session, check that you can open another one.

4. Prepare deployment by git, once, with your domain:

   ```sh
   ssh debian@SERVER sudo bash -s kanban.example.com < deploy/git-setup.sh
   git remote add vps debian@SERVER:/srv/git/super-fast-kanban.git
   ```

5. Deploy:

   ```sh
   git push vps main
   ```

   The first time takes several minutes. It ends with `https://kanban.example.com is up to date.` The HTTPS certificate
   may take a few more seconds.

If the new version does not compile or does not start, the push is refused and the previous version stays online. For
any other problem, look at `ssh debian@SERVER sudo journalctl -u super-fast-kanban -u caddy`.

- **Update**: `git pull`, then `git push vps main`.
- **Back up**: `ssh debian@SERVER sudo tar -C /var/lib/private -cz super-fast-kanban > backup.tar.gz`
- **Change a setting**: add an `Environment=` line to `deploy/super-fast-kanban.service`, commit, then
  `git push vps main`.
- **Add another application**: make it listen on another port of `127.0.0.1`, and describe its domain in a new
  `/etc/caddy/sites/*.caddy` file.

### C. Behind your own web server

Build with `cargo build --release`, then run `target/release/super-fast-kanban` as a service:

```sh
super-fast-kanban --data-dir /var/lib/super-fast-kanban --public-url https://kanban.example.com --trust-proxy
```

It listens on `127.0.0.1:3000`. Your web server must handle HTTPS, let WebSockets through and add the visitor's
address to `X-Forwarded-For`.

### Settings

| Option | Variable | Default | Purpose |
|---|---|---|---|
| `--bind` | `FK_BIND` | `127.0.0.1:3000` | listening address |
| `--data-dir` | `FK_DATA_DIR` | `data` | kanban directory |
| `--public-url` | `FK_PUBLIC_URL` | `http://<bind>` | public address, used in links |
| `--trust-proxy` | `FK_TRUST_PROXY` | no | read the IP from `X-Forwarded-For`; only behind a proxy |
| `--max-total-bytes` | `FK_MAX_TOTAL_BYTES` | 10 GiB | directory size beyond which no more kanbans can be created |
| `--max-conns-per-ip` | `FK_MAX_CONNS_PER_IP` | 100 | simultaneous connections per IP; raise it for a large team behind a single IP |
| `--creations-per-day` | `FK_CREATIONS_PER_DAY` | 200 | kanban creations and name changes, per day and per IP |

`--help` also lists the other rate, size and connection limits. Existing kanbans can still be
edited once the cap is reached: leave some headroom on the disk.

**Data.** Nothing is stored in clear. Each document is one encrypted file in `data/`, saved every
2 seconds; its name and its key are both derived from the link, which is never written to disk. Custom names
are encrypted the same way, with each visitor's token.

- **A document nobody opens for 6 months is deleted for good.** Its preferences menu can shorten this to 3 months or
  1 month, for everyone who has the link. Opening it, even without editing, starts the delay again.
- **A lost link cannot be recovered**, not even by the server's administrator: keep the links that matter.
- The server does see the text in memory while a document is open: this is not end-to-end encryption.
- Links appear in URLs, so **turn off your reverse proxy's access log** or strip the paths from it.
- Files from earlier versions are encrypted, and the clear ones deleted, the first time the server starts. Back up `data/`
  first, then delete that backup: it is in clear. `.bak` copies are not converted; the log counts them.

## Built with

[axum](https://github.com/tokio-rs/axum), [yrs](https://github.com/y-crdt/y-crdt), [Yjs](https://yjs.dev) and [CodeMirror](https://codemirror.net).
