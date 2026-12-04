# shellcheck shell=bash
# Sourced (bash) by the phone build scripts: mobile/scripts/build-ios.sh, and the Android build.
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
#
# Callers set CARGO_ENCODED_RUSTFLAGS to this on purpose: cargo then ignores RUSTFLAGS,
# build.rustflags and target.*.rustflags, and a caller's own CARGO_ENCODED_RUSTFLAGS is
# replaced. A release artefact has to come out the same on every machine, so ambient flags
# are overridden rather than appended to.
phone_rustflags() {
  local root cargo_home rustup_home sysroot
  root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd -P)
  cargo_home=${CARGO_HOME:-$HOME/.cargo}
  rustup_home=${RUSTUP_HOME:-$HOME/.rustup}
  sysroot=$(rustc --print sysroot)
  local flags=(
    "--remap-path-prefix=$HOME=/home"
    "--remap-path-prefix=$rustup_home=/rustup"
    "--remap-path-prefix=$sysroot=/rustc-sysroot"
    "--remap-path-prefix=$cargo_home=/cargo"
    "--remap-path-prefix=$root=/outcome-hyperliquid-rs"
  )
  local IFS=$'\x1f'
  printf '%s' "${flags[*]}"
}

# assert_no_host_paths <library>...
# Fails with no library, or with a library that is missing or unreadable: a check that read
# nothing must not pass.
assert_no_host_paths() {
  local lib label found=0 hits text
  if (($# == 0)); then
    echo "assert_no_host_paths: no library given" >&2
    return 1
  fi
  for lib in "$@"; do
    # The folder that names the library: the ABI (jniLibs/<abi>/) or the target
    # (target/<triple>/release/).
    label=$(basename "$(dirname "$lib")")
    if [[ "$label" == release || "$label" == debug ]]; then
      label=$(basename "$(dirname "$(dirname "$lib")")")
    fi
    if [[ ! -f "$lib" || ! -r "$lib" ]]; then
      echo "missing  $label: $lib is not a readable file" >&2
      found=1
      continue
    fi
    if ! text=$(strings -a "$lib"); then
      echo "failed   $label: could not read the strings of $(basename "$lib")" >&2
      found=1
      continue
    fi
    hits=$(grep -cF -e "$HOME" -e "/Users/" <<<"$text" || true)
    if [[ "$hits" != 0 ]]; then
      echo "leaked   $label: $hits strings in $(basename "$lib") hold a host path (\$HOME or /Users/)" >&2
      found=1
    else
      echo "ok       $label: no host paths in $(basename "$lib")"
    fi
  done
  return "$found"
}
