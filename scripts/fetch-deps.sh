#!/usr/bin/env bash
# Fetch and assemble a local sysroot from moss packages (no root required).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
DEPS="$ROOT/.deps"
mkdir -p "$DEPS"
cd "$DEPS"
moss pkg fetch -y \
  'name(libfprint)' 'name(libfprint-devel)' \
  'name(fprintd)' 'name(fprintd-pam)' \
  'name(glib2-devel)' 'name(linux-pam-devel)'
mkdir -p prefix
for stone in ./*.stone; do
  moss pkg extract -o prefix "$stone"
done
SYS="$DEPS/sysroot"
rm -rf "$SYS"
mkdir -p "$SYS/usr"
for d in "$DEPS"/prefix/*/usr; do
  cp -a "$d/." "$SYS/usr/"
done
find "$SYS" -name '*.pc' -print0 | xargs -0 sed -i "s|^prefix=/usr|prefix=$SYS/usr|"
# Drop private requires that need extra -devel packages; runtime .so lives on the host.
for pc in "$SYS"/usr/lib/pkgconfig/{glib-2.0,gio-2.0,gobject-2.0,gmodule-2.0,gmodule-no-export-2.0,gio-unix-2.0}.pc; do
  [ -f "$pc" ] || continue
  sed -i 's/^Requires\.private:.*/Requires.private:/' "$pc"
done
# Linker symlinks for -lglib-2.0 etc. (devel packages only ship .so → missing soname locally)
mkdir -p "$SYS/usr/lib64"
for lib in libgio-2.0 libgobject-2.0 libglib-2.0 libgmodule-2.0 libpam; do
  real=$(ls /usr/lib64/${lib}.so.* 2>/dev/null | head -1 || true)
  if [ -n "${real:-}" ]; then
    ln -sfn "$real" "$SYS/usr/lib/${lib}.so"
    ln -sfn "$real" "$SYS/usr/lib64/${lib}.so"
  fi
done
echo "sysroot ready: $SYS"
echo "source $DEPS/env.sh && cargo build -p fprintd -p pam-fprintd"
