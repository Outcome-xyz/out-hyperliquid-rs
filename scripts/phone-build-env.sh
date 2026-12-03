# shellcheck shell=bash
# Sourced (bash) by the phone build scripts: scripts/build-ios.sh, and the Android build.
#
#   phone_rustflags         prints CARGO_ENCODED_RUSTFLAGS for a phone `cargo build`
#   assert_no_host_paths    fails if a built library holds a path of the build machine
#
# Panic locations and debug info record source paths, and some survive into a stripped,
# linked app. Without remapping they carry the builder's home directory (the cargo registry,
# the toolchain, this checkout), which would ship in every app and in the release zip.

# The remappings, as CARGO_ENCODED_RUSTFLAGS (flags separated by 0x1f, so paths may contain
# spaces). rustc applies the last matching remapping, so the general home directory comes
# first and the more specific prefixes after it.
phone_rustflags() {
  local root cargo_home rustup_home sysroot
  root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)
  cargo_home=${CARGO_HOME:-$HOME/.cargo}
  rustup_home=${RUSTUP_HOME:-$HOME/.rustup}
  sysroot=$(rustc --print sysroot)
  local flags=(
    "--remap-path-prefix=$HOME=/home"
    "--remap-path-prefix=$rustup_home=/rustup"
    "--remap-path-prefix=$sysroot=/rustc-sysroot"
    "--remap-path-prefix=$cargo_home=/cargo"
    "--remap-path-prefix=$root=/hip4-rs"
  )
  local IFS=$'\x1f'
  printf '%s' "${flags[*]}"
}

# assert_no_host_paths <library>...
assert_no_host_paths() {
  local lib found=0 hits
  for lib in "$@"; do
    hits=$(strings -a "$lib" | grep -cF -e "$HOME" -e "/Users/" || true)
    if [[ "$hits" != 0 ]]; then
      echo "leaked   $(basename "$(dirname "$(dirname "$lib")")"): $hits strings in $(basename "$lib") hold a host path (\$HOME or /Users/)" >&2
      found=1
    else
      echo "ok       $(basename "$(dirname "$(dirname "$lib")")"): no host paths in $(basename "$lib")"
    fi
  done
  return "$found"
}
