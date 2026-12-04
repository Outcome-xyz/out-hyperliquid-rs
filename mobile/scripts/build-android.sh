#!/usr/bin/env bash
# Builds the Android libraries of outcome-hip4-uniffi into mobile/android/src/main/jniLibs
# (arm64-v8a, x86_64; API 28 and up) and the host library the JVM tests load (target/debug).
#
#   mobile/scripts/build-android.sh                 build the libraries
#   mobile/scripts/build-android.sh --release-zip   also write dist/outcome-hip4-android.zip (both
#                                            libraries and the Kotlin file) and
#                                            dist/outcome-hip4.aar (./gradlew assembleRelease)
#
# Needs cargo-ndk 4.1.2, the two Rust targets, and NDK 29.0.14206865 in ANDROID_NDK_HOME; the AAR
# also needs JAVA_HOME (JDK 17) and ANDROID_HOME.
#
# Phone builds are always `-p outcome-hip4-uniffi`: a `--workspace` build would unify the
# binding generator's features into the library (see `just mobile::tree-check`).
set -euo pipefail

release_zip=0
case "${1:-}" in
  "") ;;
  --release-zip) release_zip=1 ;;
  *) echo "usage: mobile/scripts/build-android.sh [--release-zip]" >&2; exit 2 ;;
esac

ndk_version=29.0.14206865
if [[ -z "${ANDROID_NDK_HOME:-}" ]]; then
  echo "ANDROID_NDK_HOME is unset: point it at NDK $ndk_version (\$ANDROID_HOME/ndk/$ndk_version)" >&2
  exit 1
fi
if [[ ! -d "$ANDROID_NDK_HOME" ]]; then
  echo "ANDROID_NDK_HOME ($ANDROID_NDK_HOME) is not a folder" >&2
  exit 1
fi
found_version=$(sed -n 's/^Pkg.Revision *= *//p' "$ANDROID_NDK_HOME/source.properties" 2>/dev/null || true)
if [[ "$found_version" != "$ndk_version" ]]; then
  echo "ANDROID_NDK_HOME holds NDK ${found_version:-of unknown version}; want $ndk_version" >&2
  exit 1
fi
# cargo-ndk adds its own linker flags, so another version can change the libraries' bytes
# and the release checksums.
cargo_ndk_version=4.1.2
found_cargo_ndk=$(cargo ndk --version 2>/dev/null | sed -n 's/^cargo-ndk //p' || true)
if [[ "$found_cargo_ndk" != "$cargo_ndk_version" ]]; then
  echo "cargo-ndk ${found_cargo_ndk:-is missing}; want $cargo_ndk_version: cargo install --locked cargo-ndk --version $cargo_ndk_version" >&2
  exit 1
fi

cd "$(dirname "$0")/../.."
root=$(pwd)
jni_libs=mobile/android/src/main/jniLibs
abis=(arm64-v8a x86_64)
lib_name=liboutcome_hip4_uniffi.so

# shellcheck source=mobile/scripts/phone-build-env.sh
source mobile/scripts/phone-build-env.sh
rm -rf "$jni_libs"
CARGO_ENCODED_RUSTFLAGS=$(phone_rustflags) \
  cargo ndk --platform 28 -t arm64-v8a -t x86_64 -o "$jni_libs" \
  build --locked --release -p outcome-hip4-uniffi

# The host library the JVM tests load through jna.library.path.
cargo build --locked -p outcome-hip4-uniffi

libs=()
for abi in "${abis[@]}"; do libs+=("$jni_libs/$abi/$lib_name"); done
assert_no_host_paths "${libs[@]}"
mobile/scripts/check-16kb.sh "${libs[@]}"

for lib in "${libs[@]}"; do
  kb=$(( ($(wc -c <"$lib") + 1023) / 1024 ))
  echo "size     $(basename "$(dirname "$lib")") $lib_name: ${kb} KB"
done

# The checked-in Kotlin bindings were generated from the host library; regenerate them from
# the Android library and require the same bytes. Before any release file is written, so a
# stale Kotlin file never lands in dist/.
mobile/scripts/check-bindings.sh --library "$jni_libs/arm64-v8a/$lib_name"

if ((release_zip)); then
  # Everything is built and checked before dist/ is touched: the AAR first, then both files
  # in a staging folder next to dist/, moved in only when both exist. A failed build or
  # check leaves dist/ as it was.
  (cd mobile/android && ./gradlew --quiet assembleRelease)
  aar=mobile/android/build/outputs/aar/outcome-hip4-release.aar
  mobile/scripts/check-16kb.sh "$aar"

  # The trap is set before either folder exists, so a failure between the two mktemp calls
  # still removes the first.
  out=""
  stage=""
  trap 'rm -rf ${stage:+"$stage"} ${out:+"$out"}' EXIT
  out=$(mktemp -d "$root/.dist-android.XXXXXX")
  stage=$(mktemp -d)
  # Reproducible: fixed mtimes, sorted entries, no extra attributes.
  mkdir -p "$stage/kotlin/xyz/outcome/hip4"
  cp LICENSE "$stage/LICENSE"
  cp -R "$jni_libs" "$stage/jniLibs"
  cp mobile/android/src/main/kotlin/xyz/outcome/hip4/outcome_hip4_uniffi.kt "$stage/kotlin/xyz/outcome/hip4/"
  (
    cd "$stage"
    find . -exec env TZ=UTC touch -h -t 200001010000.00 {} +
    find LICENSE jniLibs kotlin -type f | LC_ALL=C sort | TZ=UTC zip -q -X -D "$out/outcome-hip4-android.zip" -@
  )
  cp "$aar" "$out/outcome-hip4.aar"

  mkdir -p dist
  mv -f "$out/outcome-hip4-android.zip" "$out/outcome-hip4.aar" dist/
  echo "wrote    dist/outcome-hip4-android.zip"
  echo "wrote    dist/outcome-hip4.aar"
  # sha256sum on Linux, shasum on macOS; a missing tool is an error, not an empty checksum.
  if command -v sha256sum >/dev/null; then sha256=(sha256sum); else sha256=(shasum -a 256); fi
  for file in dist/outcome-hip4-android.zip dist/outcome-hip4.aar; do
    sum=$("${sha256[@]}" "$file" | cut -d' ' -f1)
    echo "sha256   $sum  $file"
  done
fi
