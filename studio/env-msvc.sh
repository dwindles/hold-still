# Standard Windows build: Visual Studio Build Tools plus the Windows SDK, with the Rust version the
# repository pins. Source it from the repository folder. Build files go to `target` unless
# CARGO_TARGET_DIR is already set.
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"  # 10 used about 15 GB of memory and filled a 32 GB PC

# Keeps this PC's folder names (and so the user's name) out of the program.
win() { cygpath -w "$1"; }
export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS="--remap-path-prefix=$(win "$HOME/.cargo")=cargo --remap-path-prefix=$(win "$HOME/.rustup")=rustup --remap-path-prefix=$(win "$CARGO_TARGET_DIR")=target --remap-path-prefix=$(win "$PWD")=hold-still -Clink-arg=/PDBALTPATH:%_PDB%"
