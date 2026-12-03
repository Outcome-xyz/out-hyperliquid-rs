#!/usr/bin/env bash
# Generates the Swift and Kotlin bindings from the host build of outcome-hip4-uniffi and
# compares them with the checked-in copies under mobile/.
#
#   mobile/scripts/check-bindings.sh           fail if the checked-in bindings are stale
#   mobile/scripts/check-bindings.sh --write   replace the checked-in bindings with fresh ones
#   mobile/scripts/check-bindings.sh --library <lib>
#                                       generate from an already built library instead, such
#                                       as the iOS static library mobile/scripts/build-ios.sh builds
#
# The generators are the vendored `uniffi-bindgen` crate, at the UniFFI version that builds
# the library. They run from the repository root, where they find mobile/uniffi/uniffi.toml.
set -euo pipefail

usage() { echo "usage: mobile/scripts/check-bindings.sh [--write] [--library <lib>]" >&2; exit 2; }
write=0
lib=
while (($#)); do
  case "$1" in
    --write) write=1 ;;
    --library) [[ $# -ge 2 && -n "$2" ]] || usage; lib=$(cd "$(dirname "$2")" && pwd)/$(basename "$2"); shift ;;
    *) usage ;;
  esac
  shift
done

cd "$(dirname "$0")/../.."

# Checked-in file -> generated file (relative to the temporary directory).
swift_dir=mobile/swift
kotlin_dir=mobile/android/src/main/kotlin
pairs=(
  "$swift_dir/Sources/OutcomeHip4/OutcomeHip4.swift" swift/OutcomeHip4.swift
  "$swift_dir/Headers/OutcomeHip4FFI.h"              swift/OutcomeHip4FFI.h
  "$swift_dir/Headers/module.modulemap"              swift/module.modulemap
  "$kotlin_dir/xyz/outcome/hip4/outcome_hip4_uniffi.kt" kotlin/xyz/outcome/hip4/outcome_hip4_uniffi.kt
)

if [[ -z "$lib" ]]; then
  cargo build --locked -p outcome-hip4-uniffi
  # Cargo's own answer for the target directory, so CARGO_TARGET_DIR and build.target-dir
  # are honoured.
  target_dir=$(cargo metadata --locked --format-version 1 --no-deps \
    | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')
  if [[ -z "$target_dir" ]]; then
    echo "could not read the target directory from cargo metadata" >&2
    exit 1
  fi
  case "$(uname -s)" in
    Darwin) lib=$target_dir/debug/liboutcome_hip4_uniffi.dylib ;;
    *) lib=$target_dir/debug/liboutcome_hip4_uniffi.so ;;
  esac
elif [[ ! -f "$lib" ]]; then
  echo "no library at $lib" >&2
  exit 1
fi
echo "from     $lib"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# The C module is OutcomeHip4FFI, matching `ffi_module_name` in uniffi.toml, so the
# generated Swift's `canImport(OutcomeHip4FFI)` finds it.
cargo run --quiet --locked -p uniffi-bindgen --bin uniffi-bindgen-swift -- \
  --swift-sources --headers --modulemap \
  --module-name OutcomeHip4FFI --modulemap-filename module.modulemap \
  "$lib" "$tmp/swift"
cargo run --quiet --locked -p uniffi-bindgen --bin uniffi-bindgen -- \
  generate "$lib" --language kotlin --no-format --out-dir "$tmp/kotlin"

# Every generated file must be one we check in: a new one means this list is out of date.
expected=$(for ((i = 1; i < ${#pairs[@]}; i += 2)); do echo "${pairs[i]}"; done | sort)
generated=$(cd "$tmp" && find swift kotlin -type f | sort)
if [[ "$expected" != "$generated" ]]; then
  echo "the generators wrote other files than mobile/scripts/check-bindings.sh expects:" >&2
  diff <(echo "$expected") <(echo "$generated") >&2 || true
  exit 1
fi

stale=0
for ((i = 0; i < ${#pairs[@]}; i += 2)); do
  dest=${pairs[i]}
  src=$tmp/${pairs[i + 1]}
  if ((write)); then
    mkdir -p "$(dirname "$dest")"
    cp "$src" "$dest"
    echo "wrote    $dest"
  elif [[ ! -f "$dest" ]]; then
    echo "missing  $dest" >&2
    stale=1
  elif ! diff -u "$dest" "$src" >&2; then
    stale=1
  else
    echo "ok       $dest"
  fi
done

if ((stale)); then
  echo "bindings are stale: run mobile/scripts/check-bindings.sh --write" >&2
  exit 1
fi
