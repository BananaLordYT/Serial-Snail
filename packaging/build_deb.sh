#!/usr/bin/env bash
# Builds dist/serial-snail_<version>_amd64.deb. Run on Linux (or WSL) from anywhere.
# Needs: cargo, dpkg-deb, and the dev packages
#   sudo apt install build-essential pkg-config libasound2-dev libx11-dev libxi-dev libgl1-mesa-dev
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

version="$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -n1)"
arch="$(dpkg --print-architecture)"
target_dir="${CARGO_TARGET_DIR:-$root/target}"

# rust-toolchain.toml pins the Windows MSVC toolchain; on Linux use the host's stable
RUSTUP_TOOLCHAIN=stable cargo build --release

pkg="$(mktemp -d)/serial-snail_${version}_${arch}"
install -Dm755 "$target_dir/release/serial_snail" "$pkg/usr/games/serial-snail"
install -Dm644 packaging/icon.png "$pkg/usr/share/icons/hicolor/256x256/apps/serial-snail.png"
install -Dm644 packaging/serial-snail.desktop "$pkg/usr/share/applications/serial-snail.desktop"

mkdir -p "$pkg/DEBIAN"
size_kb="$(du -sk "$pkg/usr" | cut -f1)"
cat > "$pkg/DEBIAN/control" <<EOF
Package: serial-snail
Version: $version
Section: games
Priority: optional
Architecture: $arch
Installed-Size: $size_kb
Depends: libc6, libasound2 | libasound2t64, libgl1, libx11-6, libxi6
Maintainer: Serial Snail <noreply@localhost>
Description: Snails chase your cursor. Don't let them touch it.
 Serial Snail is a game where snails slowly hunt your mouse cursor.
 If one touches it you die, and that game's save is deleted forever.
 Survive an hour to be crowned, squash snails in killer mode, earn
 coins and spend them in Snaly's shop.
EOF

# refresh the menu and icon caches after install/remove (harmless if missing)
for s in postinst postrm; do
  cat > "$pkg/DEBIAN/$s" <<'EOF'
#!/bin/sh
set -e
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q /usr/share/applications || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
exit 0
EOF
  chmod 755 "$pkg/DEBIAN/$s"
done

mkdir -p dist
dpkg-deb --root-owner-group --build "$pkg" "dist/serial-snail_${version}_${arch}.deb"
echo "built dist/serial-snail_${version}_${arch}.deb"
