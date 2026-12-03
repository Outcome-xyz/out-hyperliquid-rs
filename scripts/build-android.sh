#!/usr/bin/env bash
# Builds the Android libraries of outcome-hip4-uniffi into bindings/android/src/main/jniLibs
# (arm64-v8a, x86_64; API 28 and up) and the host library the JVM tests load (target/debug).
#
#   scripts/build-android.sh                 build the libraries
#   scripts/build-android.sh --release-zip   also write dist/outcome-hip4-android.zip (both
#                                            libraries and the Kotlin file) and
#                                            dist/outcome-hip4.aar (./gradlew assembleRelease)
#
# Needs cargo-ndk, the two Rust targets, and NDK 29.0.14206865 in ANDROID_NDK_HOME; the AAR
# also needs JAVA_HOME (JDK 17) and ANDROID_HOME.
#
# Phone builds are always `-p outcome-hip4-uniffi`: a `--workspace` build would unify the
# binding generator's features into the library (see `just phone-tree-check`).
set -euo pipefail

release_zip=0
case "${1:-}" in
  "") ;;
  --release-zip) release_zip=1 ;;
  *) echo "usage: scripts/build-android.sh [--release-zip]" >&2; exit 2 ;;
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
if ! cargo ndk --version >/dev/null 2>&1; then
  echo "cargo-ndk is missing: cargo install --locked cargo-ndk" >&2
  exit 1
fi

cd "$(dirname "$0")/.."
root=$(pwd)
jni_libs=bindings/android/src/main/jniLibs
abis=(arm64-v8a x86_64)
lib_name=liboutcome_hip4_uniffi.so

# shellcheck source=scripts/phone-build-env.sh
source scripts/phone-build-env.sh
rm -rf "$jni_libs"
CARGO_ENCODED_RUSTFLAGS=$(phone_rustflags) \
  cargo ndk --platform 28 -t arm64-v8a -t x86_64 -o "$jni_libs" \
  build --locked --release -p outcome-hip4-uniffi

# The host library the JVM tests load through jna.library.path.
cargo build --locked -p outcome-hip4-uniffi

libs=()
for abi in "${abis[@]}"; do libs+=("$jni_libs/$abi/$lib_name"); done
assert_no_host_paths "${libs[@]}"
scripts/check-16kb.sh "${libs[@]}"

for lib in "${libs[@]}"; do
  kb=$(( ($(wc -c <"$lib") + 1023) / 1024 ))
  echo "size     $(basename "$(dirname "$lib")") $lib_name: ${kb} KB"
done

if ((release_zip)); then
  mkdir -p dist
  zip=$root/dist/outcome-hip4-android.zip
  rm -f "$zip"
  # Reproducible: fixed mtimes, sorted entries, no extra attributes.
  stage=$(mktemp -d)
  trap 'rm -rf "$stage"' EXIT
  mkdir -p "$stage/kotlin/xyz/outcome/hip4"
  cp -R "$jni_libs" "$stage/jniLibs"
  cp bindings/android/src/main/kotlin/xyz/outcome/hip4/outcome_hip4_uniffi.kt "$stage/kotlin/xyz/outcome/hip4/"
  (
    cd "$stage"
    find . -exec env TZ=UTC touch -h -t 200001010000.00 {} +
    find jniLibs kotlin -type f | LC_ALL=C sort | TZ=UTC zip -q -X -D "$zip" -@
  )
  echo "wrote    dist/outcome-hip4-android.zip"

  (cd bindings/android && ./gradlew --quiet assembleRelease)
  cp bindings/android/build/outputs/aar/outcome-hip4-release.aar dist/outcome-hip4.aar
  echo "wrote    dist/outcome-hip4.aar"
  for file in dist/outcome-hip4-android.zip dist/outcome-hip4.aar; do
    echo "sha256   $(shasum -a 256 "$file" | cut -d' ' -f1)  $file"
  done
fi

# The checked-in Kotlin bindings were generated from the host library; regenerate them from
# the Android library and require the same bytes.
scripts/check-bindings.sh --library "$jni_libs/arm64-v8a/$lib_name"
