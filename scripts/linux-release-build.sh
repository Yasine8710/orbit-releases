#!/bin/bash
# Release build of the Linux binary inside an Ubuntu 22.04 chroot: its glibc (2.35) is the oldest the packages support.
# Then: scripts/linux-package.sh <chroot>/root/orbit/src/target/release/orbit <out dir>
# usage (root, on Ubuntu or Debian): scripts/linux-release-build.sh [chroot dir, default /srv/jammy]
set -euo pipefail
J=${1:-/srv/jammy}
repo=$(cd "$(dirname "$0")/.." && pwd)
if [ ! -x "$J/usr/bin/apt-get" ]; then
    apt-get install -yq debootstrap >/dev/null
    debootstrap --variant=minbase jammy "$J" http://archive.ubuntu.com/ubuntu >/dev/null
fi
for m in proc sys dev dev/pts; do mountpoint -q "$J/$m" || mount --bind "/$m" "$J/$m"; done
cp /etc/resolv.conf "$J/etc/resolv.conf"
cat > "$J/etc/apt/sources.list" <<EOF
deb http://archive.ubuntu.com/ubuntu jammy main universe
deb http://archive.ubuntu.com/ubuntu jammy-updates main universe
deb http://security.ubuntu.com/ubuntu jammy-security main universe
EOF
chroot "$J" bash -c "export DEBIAN_FRONTEND=noninteractive; apt-get update -q >/dev/null && apt-get install -yq --no-install-recommends build-essential pkg-config curl ca-certificates libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev libxdo-dev >/dev/null && apt-get clean"
chroot "$J" bash -c "[ -x /root/.cargo/bin/cargo ] || curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal >/dev/null"
mkdir -p "$J/root/orbit"
rsync -a --delete --exclude target "$repo/src/" "$J/root/orbit/src/"
rsync -a --delete "$repo/data/" "$J/root/orbit/data/"
chroot "$J" bash -c ". /root/.cargo/env; cd /root/orbit/src && cargo build --release -q -p orbit-app"
bin=$J/root/orbit/src/target/release/orbit
ls -l "$bin"
echo "needs $(objdump -T "$bin" | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1)"
