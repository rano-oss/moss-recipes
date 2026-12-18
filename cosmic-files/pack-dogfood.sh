#!/usr/bin/env bash
# Pack local cosmic-files + smb-rs for the native-vfs stone upstream.
set -euo pipefail

RECIPE_DIR="$(cd "$(dirname "$0")" && pwd)"
CF_SRC="${CF_SRC:-/home/rano/Public/cosmic-files}"
SMB_SRC="${SMB_SRC:-/home/rano/Public/smb-rs}"
OUT="$RECIPE_DIR/dogfood.tar.xz"

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

mkdir -p "$TMP/root"
tar -C "$CF_SRC" \
  --exclude=target --exclude=.git --exclude='*.stone' \
  --exclude=heaptrack* --exclude=vendor --exclude=vendor.tar \
  -cf - . | tar -C "$TMP/root" -xf -

# Only the crates cosmic-files needs (avoid nested workspace).
mkdir -p "$TMP/root/_smb-rs"
for crate in smb-rs-fs smb-rs-fuse nfs-rs-fuse mtp-rs-fuse; do
  tar -C "$SMB_SRC/$crate" \
    --exclude=target --exclude=.git \
    -cf - . | tar -C "$TMP/root/_smb-rs" -xf - --xform "s|^|$crate/|"
done

# Path deps → bundled crates; flatten smb-rs workspace inheritance for boulder.
sed -i \
  -e 's|path = "../smb-rs/smb-rs-fs"|path = "./_smb-rs/smb-rs-fs"|g' \
  -e 's|path = "../smb-rs/smb-rs-fuse"|path = "./_smb-rs/smb-rs-fuse"|g' \
  -e 's|path = "../smb-rs/nfs-rs-fuse"|path = "./_smb-rs/nfs-rs-fuse"|g' \
  -e 's|path = "../smb-rs/mtp-rs-fuse"|path = "./_smb-rs/mtp-rs-fuse"|g' \
  "$TMP/root/Cargo.toml"

# smb-rs-fs: no workspace = true
cat > "$TMP/root/_smb-rs/smb-rs-fs/Cargo.toml" <<'EOF'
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

# smb-rs-fuse: path to sibling fs crate
cat > "$TMP/root/_smb-rs/smb-rs-fuse/Cargo.toml" <<'EOF'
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

cat > "$TMP/root/_smb-rs/nfs-rs-fuse/Cargo.toml" <<'EOF'
[package]
name = "nfs-rs-fuse"
version = "0.1.0"
edition = "2024"
license = "MIT OR Apache-2.0"
rust-version = "1.90"
description = "Minimal NFSv3 FUSE filesystem for Cosmic Files"

[dependencies]
nfs3_client = { version = "0.9", features = ["tokio"] }
fuser = "0.15"
anyhow = "1"
tokio = { version = "1", features = ["rt-multi-thread", "net", "io-util"] }
parking_lot = "0.12"
libc = "0.2"
tracing = "0.1"
EOF

cat > "$TMP/root/_smb-rs/mtp-rs-fuse/Cargo.toml" <<'EOF'
[package]
name = "mtp-rs-fuse"
version = "0.1.0"
edition = "2024"
license = "MIT OR Apache-2.0"
rust-version = "1.90"
description = "Thin FUSE mount helpers over mtp-mount / mtp-rs for Cosmic Files"

[dependencies]
anyhow = "1"
mtp-mount = "0.6"
mtp-rs = "0.35"
fuser = "0.18"
tokio = { version = "1", features = ["rt-multi-thread", "macros", "sync", "time"] }
tracing = "0.1"
EOF

(
  cd "$TMP/root"
  cargo update -p smb-rs-fs -p smb-rs-fuse -p nfs-rs-fuse -p mtp-rs-fuse
)

(cd "$TMP" && tar -cJf "$OUT" root)
sha256sum "$OUT" | tee "$RECIPE_DIR/dogfood.sha256"
du -h "$OUT"
