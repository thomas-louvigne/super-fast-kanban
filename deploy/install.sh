#!/bin/bash
# Compiles and installs the version it comes with. Run on the server by `git push`, see git-setup.sh.
set -euo pipefail
domain=${1:?usage: install.sh DOMAIN}
cd "$(dirname "$0")/.."
bin=/usr/local/bin/super-fast-kanban

# -m: with the dates of the commits, cargo could miss a change.
tar -c . | sudo -Hu builder bash -c '
  set -euo pipefail
  mkdir -p ~/super-fast-kanban && cd ~/super-fast-kanban
  rm -rf src && mkdir src && tar -xm -C src && cd src
  CARGO_TARGET_DIR=../target nice ~/.cargo/bin/cargo build --release --locked'

for file in super-fast-kanban.service super-fast-kanban.caddy; do
  sed -i "/^#/!s/DOMAIN/$domain/" "deploy/$file"
done
if [ -e "$bin" ]; then sudo cp "$bin" "$bin.old"; fi
sudo install -m 755 /home/builder/super-fast-kanban/target/release/super-fast-kanban "$bin"
sudo install -m 644 deploy/super-fast-kanban.service /etc/systemd/system/
sudo install -m 644 deploy/super-fast-kanban.caddy /etc/caddy/sites/
sudo systemctl daemon-reload
sudo systemctl enable --quiet super-fast-kanban
sudo systemctl restart super-fast-kanban

if ! curl -fs --retry 10 --retry-delay 1 --retry-connrefused -o /dev/null http://127.0.0.1:3000/; then
  sudo journalctl -u super-fast-kanban -n 20 --no-pager
  if [ -e "$bin.old" ]; then
    sudo mv "$bin.old" "$bin"
    sudo systemctl restart super-fast-kanban
    echo "The new version does not answer: the previous one is back."
  fi
  exit 1
fi
sudo caddy validate --config /etc/caddy/Caddyfile > /dev/null 2>&1 || { echo "Invalid Caddy configuration."; exit 1; }
sudo systemctl reload caddy
echo "https://$domain is up to date."
