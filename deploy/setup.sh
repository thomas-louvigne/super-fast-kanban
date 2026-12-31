#!/bin/bash
# Secures a new Debian 13 server and installs Caddy. Run once, as root; running it again is harmless:
#   ssh root@SERVER bash -s < deploy/setup.sh          (or: ssh debian@SERVER sudo bash -s < ...)
set -euo pipefail

# A function, so that no command can swallow the rest of a script read from SSH.
main() {
export DEBIAN_FRONTEND=noninteractive

# Passwords are about to be refused: without a key, nobody could log in again.
home=$(getent passwd "${SUDO_USER:-root}" | cut -d: -f6)
if ! [ -s "$home/.ssh/authorized_keys" ]; then
  echo "No SSH key in $home/.ssh/authorized_keys: run ssh-copy-id first." >&2
  exit 1
fi

apt-get update
apt-get -y full-upgrade
apt-get -y install sudo curl gpg ufw unattended-upgrades

# --- SSH: keys only. Named 00- because the first value read wins.
cat > /etc/ssh/sshd_config.d/00-keys-only.conf <<'EOF'
PasswordAuthentication no
KbdInteractiveAuthentication no
PermitRootLogin prohibit-password
EOF
sshd -t
systemctl reload ssh

# --- Firewall: SSH and web only. Applications listen on 127.0.0.1, behind Caddy.
sshd -T | awk '$1 == "port" { print $2 "/tcp" }' | while read -r port; do ufw allow "$port"; done
ufw allow 80/tcp
ufw allow 443
ufw default deny incoming
ufw --force enable

# --- Caddy, from its own repository: Debian's version is years behind.
repo=https://dl.cloudsmith.io/public/caddy/stable
keyring=/usr/share/keyrings/caddy-stable-archive-keyring.gpg
curl -fsSL "$repo/gpg.key" | gpg --dearmor --yes -o "$keyring"
echo "deb [signed-by=$keyring] $repo/deb/debian any-version main" > /etc/apt/sources.list.d/caddy-stable.list
apt-get update
apt-get -y install caddy
mkdir -p /etc/caddy/sites
cat > /etc/caddy/Caddyfile <<'EOF'
{
	# Links to documents are secrets: keep addresses out of the logs.
	log default {
		format filter {
			wrap json
			fields {
				request>uri delete
				request>headers>Referer delete
			}
		}
	}
}

# One file per application.
import sites/*.caddy
EOF
systemctl reload-or-restart caddy

# --- Security updates every night, restarting at 4 when the kernel needs it.
cat > /etc/apt/apt.conf.d/52-automatic-updates <<'EOF'
APT::Periodic::Update-Package-Lists "1";
APT::Periodic::Unattended-Upgrade "1";
Unattended-Upgrade::Origins-Pattern { "site=dl.cloudsmith.io"; };
Unattended-Upgrade::Automatic-Reboot "true";
Unattended-Upgrade::Automatic-Reboot-Time "04:00";
EOF

echo "Done. Before closing this session, check that you can open another one."
}

main < /dev/null
