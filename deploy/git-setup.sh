#!/bin/bash
# Lets a server prepared by setup.sh be deployed to with `git push`. Run once, as root; running it again is harmless:
#   ssh debian@SERVER sudo bash -s kanban.example.com < deploy/git-setup.sh
set -euo pipefail

# A function, so that no command can swallow the rest of a script read from SSH.
main() {
export DEBIAN_FRONTEND=noninteractive
domain=${1:?usage: git-setup.sh DOMAIN}
apt-get update
apt-get -y install git gcc libc6-dev curl

# Compiling can take more memory than a small server has.
if [ -z "$(swapon --noheadings)" ] && [ "$(awk '/^MemTotal/ { print $2 }' /proc/meminfo)" -lt 4000000 ]; then
  fallocate -l 2G /swapfile
  chmod 600 /swapfile
  mkswap /swapfile
  swapon /swapfile
  echo '/swapfile none swap sw 0 0' >> /etc/fstab
fi

# Dependencies run code while compiling: this account has no rights on the server.
id builder > /dev/null 2>&1 || useradd --create-home --shell /bin/bash builder
sudo -Hu builder bash -c 'cd && { [ -x .cargo/bin/cargo ] ||
  curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal; }'

repo=/srv/git/super-fast-kanban.git
mkdir -p "$repo"
git init --quiet --bare --initial-branch=main "$repo"
# Before the push is accepted: if anything fails, it is refused and can be sent again.
cat > "$repo/hooks/pre-receive" <<EOF
#!/bin/bash
set -euo pipefail
while read -r _ commit ref; do
  if [ "\$ref" != refs/heads/main ] || [[ \$commit =~ ^0+\$ ]]; then
    echo "Only main can be pushed here." >&2
    exit 1
  fi
  files=\$(mktemp -d)
  trap 'rm -rf "\$files"' EXIT
  git archive "\$commit" | tar -x -C "\$files"
  bash "\$files/deploy/install.sh" "$domain" < /dev/null
done
EOF
chmod +x "$repo/hooks/pre-receive"
chown -R "${SUDO_USER:-root}:" "$repo"
echo "Done. Now: git remote add vps ${SUDO_USER:-root}@SERVER:$repo && git push vps main"
}

main "$@" < /dev/null
