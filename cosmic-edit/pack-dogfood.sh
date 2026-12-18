#!/usr/bin/env bash
# Pack local cosmic-edit + cosmic-files + smb-rs (+ dbus-settings pin) for native-vfs.
set -euo pipefail

RECIPE_DIR="$(cd "$(dirname "$0")" && pwd)"
EDIT_SRC="${EDIT_SRC:-/home/rano/Public/cosmic-edit}"
CF_SRC="${CF_SRC:-/home/rano/Public/cosmic-files}"
SMB_SRC="${SMB_SRC:-/home/rano/Public/smb-rs}"
DBUS_SRC="${DBUS_SRC:-/home/rano/Public/dbus-settings-bindings}"
OUT="$RECIPE_DIR/dogfood.tar.xz"

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

mkdir -p "$TMP/root"
tar -C "$EDIT_SRC" \
  --exclude=target --exclude=.git --exclude='*.stone' \
  --exclude=heaptrack* --exclude=vendor --exclude=vendor.tar \
  -cf - . | tar -C "$TMP/root" -xf -

# Bundled cosmic-files (native-vfs).
mkdir -p "$TMP/root/_cosmic-files"
tar -C "$CF_SRC" \
  --exclude=target --exclude=.git --exclude='*.stone' \
  --exclude=heaptrack* --exclude=vendor --exclude=vendor.tar \
  -cf - . | tar -C "$TMP/root/_cosmic-files" -xf -

# smb-rs crates nested under cosmic-files.
mkdir -p "$TMP/root/_cosmic-files/_smb-rs"
for crate in smb-rs-fs smb-rs-fuse; do
  tar -C "$SMB_SRC/$crate" \
    --exclude=target --exclude=.git \
    -cf - . | tar -C "$TMP/root/_cosmic-files/_smb-rs" -xf - --xform "s|^|$crate/|"
done

# dbus-settings pin (package renamed on HEAD; libcosmic e7f278d needs old name).
# Flatten out of the dbus-settings workspace for boulder.
mkdir -p "$TMP/root/_dbus-settings-bindings/cosmic-settings-daemon"
tar -C "$DBUS_SRC/cosmic-settings-daemon" \
  --exclude=target --exclude=.git --exclude=Cargo.toml \
  -cf - . | tar -C "$TMP/root/_dbus-settings-bindings/cosmic-settings-daemon" -xf -
cat > "$TMP/root/_dbus-settings-bindings/cosmic-settings-daemon/Cargo.toml" <<'EOF'
[package]
name = "cosmic-settings-daemon"
version = "0.1.0"
edition = "2024"

[dependencies]
zbus = { version = "5.14.0" }
EOF

# --- rewrite path deps ---
# edit → bundled cosmic-files + dbus-settings
sed -i \
  -e 's|path = "../cosmic-files"|path = "./_cosmic-files"|g' \
  -e 's|path = "../dbus-settings-bindings/cosmic-settings-daemon"|path = "./_dbus-settings-bindings/cosmic-settings-daemon"|g' \
  "$TMP/root/Cargo.toml"

# cosmic-files → bundled smb-rs
sed -i \
  -e 's|path = "../smb-rs/smb-rs-fs"|path = "./_smb-rs/smb-rs-fs"|g' \
  -e 's|path = "../smb-rs/smb-rs-fuse"|path = "./_smb-rs/smb-rs-fuse"|g' \
  "$TMP/root/_cosmic-files/Cargo.toml"

# Flatten smb-rs workspace inheritance for boulder.
cat > "$TMP/root/_cosmic-files/_smb-rs/smb-rs-fs/Cargo.toml" <<'EOF'
[package]
name = "smb-rs-fs"
version = "0.1.0"
edition = "2024"
license = "MIT OR Apache-2.0"
rust-version = "1.90"
description = "Thin async SMB filesystem facade over smb2"
repository = "https://github.com/rano-oss/smb-rs"

[dependencies]
smb2 = { version = "0.43", default-features = true }
thiserror = "2"
url = "2"
tokio = { version = "1", features = ["rt-multi-thread", "macros", "fs", "io-util"] }
tracing = "0.1"

[dev-dependencies]
tokio = { version = "1", features = ["rt-multi-thread", "macros"] }
tempfile = "3"
EOF

cat > "$TMP/root/_cosmic-files/_smb-rs/smb-rs-fuse/Cargo.toml" <<'EOF'
[package]
name = "smb-rs-fuse"
version = "0.1.0"
edition = "2024"
license = "MIT OR Apache-2.0"
rust-version = "1.90"
description = "FUSE filesystem backed by smb-rs-fs"
repository = "https://github.com/rano-oss/smb-rs"

[dependencies]
smb-rs-fs = { path = "../smb-rs-fs" }
anyhow = "1"
tokio = { version = "1", features = ["rt-multi-thread", "macros", "fs", "io-util"] }
tracing = "0.1"
fuser = "0.15"
parking_lot = "0.12"
libc = "0.2"
EOF

(
  export AR="${AR:-llvm-ar}"
  cd "$TMP/root"
  # Refresh path deps so boulder `%cargo_fetch` (--locked) succeeds.
  cargo update -p smb-rs-fs -p smb-rs-fuse -p cosmic-files
  cargo update -p cosmic-settings-daemon || true
)

(cd "$TMP" && tar -cJf "$OUT" root)
sha256sum "$OUT" | tee "$RECIPE_DIR/dogfood.sha256"
du -h "$OUT"
