#!/usr/bin/env sh
# Cross-compile whatsappbridge-daemon (Rust) for FreeBSD amd64 from macOS/Linux,
# or build natively when already running on FreeBSD.
#
# Cross builds use rustup + rust-lld + a cached minimal FreeBSD linker sysroot
# (same approach as os-stealth-tunnels), plus a C cross compiler for the
# bundled SQLite and ring dependencies.
#
# Usage: sh scripts/build-freebsd.sh          # x86_64 (default)
#        WAB_TARGET=aarch64-unknown-freebsd sh scripts/build-freebsd.sh
set -eu

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
TARGET="${WAB_TARGET:-x86_64-unknown-freebsd}"
OUT_DIR="$REPO_ROOT/dist"
OUT_BIN="$OUT_DIR/whatsappbridge-daemon-freebsd-amd64"
SYSROOT_DIR="${FREEBSD_SYSROOT:-$REPO_ROOT/.freebsd-sysroot}"
FREEBSD_REL="${FREEBSD_REL:-14.4-RELEASE}"
BASE_TXZ_URL="https://download.freebsd.org/releases/amd64/${FREEBSD_REL}/base.txz"

mkdir -p "$OUT_DIR"

if [ "$(uname -s)" = "FreeBSD" ]; then
    echo "==> Building natively on FreeBSD..."
    cd "$REPO_ROOT/daemon"
    cargo build --release
    cp "target/release/whatsappbridge-daemon" "$OUT_BIN"
    chmod +x "$OUT_BIN"
    ls -lh "$OUT_BIN"
    exit 0
fi

# lock_api 0.5 needs a recent nightly; stable always builds clean.
export RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-stable}"

# Ensure the Rust target is installed
if ! rustup target list --installed | grep -q "^${TARGET}$"; then
    echo "==> Installing Rust target ${TARGET}..."
    rustup target add "$TARGET"
fi

# Find rust-lld shipped with the rustup toolchain
SYSROOT_HOST="$(rustc --print sysroot)"
RUST_LLD="$(find "$SYSROOT_HOST" -name 'rust-lld' -type f 2>/dev/null | head -n 1 || true)"
if [ -z "$RUST_LLD" ]; then
    echo "ERROR: rust-lld not found under $SYSROOT_HOST" >&2
    exit 1
fi

# Fetch the minimal FreeBSD linker sysroot (crt objects + libs + headers) once.
if [ ! -f "$SYSROOT_DIR/usr/lib/crt1.o" ] || [ ! -d "$SYSROOT_DIR/usr/include" ]; then
    echo "==> Downloading minimal FreeBSD ${FREEBSD_REL} sysroot into ${SYSROOT_DIR}..."
    rm -rf "$SYSROOT_DIR"
    mkdir -p "$SYSROOT_DIR"
    curl -sfL "$BASE_TXZ_URL" | tar -xJf - -C "$SYSROOT_DIR" \
        './usr/lib/crt*.o' \
        './usr/lib/Scrt*.o' \
        './usr/lib/libc.so*' \
        './usr/lib/libc_nonshared.a' \
        './usr/lib/libssp_nonshared.a' \
        './usr/lib/libm.so*' \
        './usr/lib/libthr.so*' \
        './usr/lib/libpthread.so*' \
        './usr/lib/librt.so*' \
        './usr/lib/libutil.so*' \
        './usr/lib/libgcc_s.so*' \
        './usr/lib/libcompiler_rt.a' \
        './usr/lib/libgcc.a' \
        './usr/lib/libexecinfo.so*' \
        './usr/lib/libkvm.so*' \
        './usr/lib/libprocstat.so*' \
        './usr/lib/libmemstat.so*' \
        './usr/lib/libdevstat.so*' \
        './usr/lib/libelf.so*' \
        './usr/include' \
        './lib/libc.so*' \
        './lib/libm.so*' \
        './lib/librt.so*' \
        './lib/libthr.so*' \
        './lib/libutil.so*' \
        './lib/libgcc_s.so*' \
        './lib/libelf.so*' \
        2>/dev/null || true

    if [ ! -f "$SYSROOT_DIR/usr/lib/crt1.o" ]; then
        echo "ERROR: Failed to extract FreeBSD sysroot from $BASE_TXZ_URL" >&2
        exit 1
    fi
fi

# Tiny linker wrapper invoking rust-lld with the FreeBSD PIE CRT objects.
LINKER_WRAPPER="$SYSROOT_DIR/freebsd-lld.sh"
cat > "$LINKER_WRAPPER" <<EOF
#!/usr/bin/env sh
if [ "\${1:-}" = "-flavor" ]; then
    f1="\$1"; f2="\$2"; shift 2
    exec "$RUST_LLD" "\$f1" "\$f2" \\
        "$SYSROOT_DIR/usr/lib/Scrt1.o" \\
        "$SYSROOT_DIR/usr/lib/crti.o" \\
        "$SYSROOT_DIR/usr/lib/crtbeginS.o" \\
        "\$@" \\
        "$SYSROOT_DIR/usr/lib/crtendS.o" \\
        "$SYSROOT_DIR/usr/lib/crtn.o"
else
    exec "$RUST_LLD" \\
        "$SYSROOT_DIR/usr/lib/Scrt1.o" \\
        "$SYSROOT_DIR/usr/lib/crti.o" \\
        "$SYSROOT_DIR/usr/lib/crtbeginS.o" \\
        "\$@" \\
        "$SYSROOT_DIR/usr/lib/crtendS.o" \\
        "$SYSROOT_DIR/usr/lib/crtn.o"
fi
EOF
chmod +x "$LINKER_WRAPPER"

# C cross compiler for the bundled SQLite / ring crates: Apple clang works
# with an explicit --target; full LLVM (brew install llvm) also fine.
CROSS_CC="${WAB_CROSS_CC:-}"
if [ -z "$CROSS_CC" ]; then
    for c in clang /opt/homebrew/opt/llvm/bin/clang /usr/local/opt/llvm/bin/clang; do
        if command -v "$c" >/dev/null 2>&1; then
            CROSS_CC="$(command -v "$c")"
            break
        fi
    done
fi
if [ -z "$CROSS_CC" ]; then
    echo "ERROR: no C compiler found for the cross build (bundled SQLite/ring need one)." >&2
    echo "       Install LLVM (brew install llvm) or build on FreeBSD instead." >&2
    exit 1
fi

# Archive tool must support ELF members: Apple's ar silently skips them.
# Prefer the rustup-provided llvm-ar, then homebrew LLVM/binutils, then ar.
CROSS_AR="${WAB_CROSS_AR:-}"
if [ -z "$CROSS_AR" ]; then
    for c in "$SYSROOT_HOST/lib/rustlib/aarch64-apple-darwin/bin/llvm-ar" \
             "$SYSROOT_HOST/lib/rustlib/x86_64-apple-darwin/bin/llvm-ar" \
             llvm-ar /opt/homebrew/opt/llvm/bin/llvm-ar \
             /opt/homebrew/opt/binutils/bin/ar; do
        if [ -x "$c" ] || command -v "$c" >/dev/null 2>&1; then
            CROSS_AR="$(command -v "$c" 2>/dev/null || echo "$c")"
            break
        fi
    done
fi
[ -n "$CROSS_AR" ] || CROSS_AR="ar"

echo "==> Cross-compiling whatsappbridge-daemon for ${TARGET} (FreeBSD ${FREEBSD_REL}, CC=${CROSS_CC})..."
cd "$REPO_ROOT/daemon"

# FreeBSD target version follows the sysroot release major (14.4-RELEASE ->
# freebsd14.0 target triple) so bumping FREEBSD_REL keeps CFLAGS consistent.
FREEBSD_VER="$(echo "${FREEBSD_REL}" | cut -d. -f1).0"
TARGET_UPPER="$(echo "$TARGET" | tr 'a-z-' 'A-Z_')"
TARGET_LOWER="$(echo "$TARGET" | tr '-' '_')"
export CARGO_TARGET_${TARGET_UPPER}_LINKER="$LINKER_WRAPPER"

# cc crate checks env in both camel-target and upper-target spellings.
CC_VALUE="$CROSS_CC"
AR_VALUE="$CROSS_AR"
CFLAGS_VALUE="--target=${TARGET}${FREEBSD_VER} --sysroot=${SYSROOT_DIR} -I${SYSROOT_DIR}/usr/include"
while read -r VAR VAL; do
    export "${VAR}_${TARGET_UPPER}=$VAL"
    export "${VAR}_${TARGET_LOWER}=$VAL"
done <<ENVLIST
CC ${CC_VALUE}
AR ${AR_VALUE}
CFLAGS ${CFLAGS_VALUE}
ENVLIST

export RUSTFLAGS="-C linker-flavor=ld.lld -C link-arg=--sysroot=${SYSROOT_DIR} -C link-arg=-L${SYSROOT_DIR}/usr/lib -C link-arg=-L${SYSROOT_DIR}/lib -C link-arg=--dynamic-linker=/libexec/ld-elf.so.1"
cargo build --release --target "$TARGET"

cp "target/${TARGET}/release/whatsappbridge-daemon" "$OUT_BIN"
chmod +x "$OUT_BIN"
file "$OUT_BIN"
ls -lh "$OUT_BIN"
