#!/usr/bin/env bash
# Checks native libraries load on Android devices with 16 KB memory pages (required for apps
# targeting Android 15 on Google Play).
#
#   scripts/check-16kb.sh <apk>...   every lib/*/*.so in the APK, the ABI folders, and zipalign
#   scripts/check-16kb.sh <so>...    a library on its own (scripts/build-android.sh uses this)
#
# A library passes when every ELF LOAD segment is aligned to at least 0x4000. An APK also
# needs exactly the arm64-v8a and x86_64 folders, and its uncompressed libraries aligned to
# 16 KB inside the zip (`zipalign -c -P 16`). Needs ANDROID_NDK_HOME (llvm-readelf) and, for
# an APK, ANDROID_HOME (build-tools 35.0.0 zipalign).
set -euo pipefail

if (($# == 0)); then
  echo "usage: scripts/check-16kb.sh <apk|so>..." >&2
  exit 2
fi
if [[ -z "${ANDROID_NDK_HOME:-}" || ! -d "$ANDROID_NDK_HOME" ]]; then
  echo "ANDROID_NDK_HOME is unset or not a folder" >&2
  exit 1
fi
readelf=
for candidate in "$ANDROID_NDK_HOME"/toolchains/llvm/prebuilt/*/bin/llvm-readelf; do
  [[ -x "$candidate" ]] && readelf=$candidate && break
done
if [[ -z "$readelf" ]]; then
  echo "no llvm-readelf under $ANDROID_NDK_HOME/toolchains/llvm/prebuilt" >&2
  exit 1
fi

failed=0

# check_so <file> <label>: every LOAD segment aligned to 16 KB or more.
check_so() {
  local so=$1 label=$2 aligns align smallest='' count=0
  if ! aligns=$("$readelf" -lW "$so" | awk '$1 == "LOAD" { print $NF }'); then
    echo "failed   $label: llvm-readelf could not read it" >&2
    failed=1
    return
  fi
  if [[ -z "$aligns" ]]; then
    echo "failed   $label: no LOAD segments" >&2
    failed=1
    return
  fi
  for align in $aligns; do
    count=$((count + 1))
    if [[ ! "$align" =~ ^0x[0-9a-fA-F]+$ ]]; then
      echo "failed   $label: unreadable alignment $align" >&2
      failed=1
      return
    fi
    if [[ -z "$smallest" ]] || ((align < smallest)); then smallest=$align; fi
  done
  if ((smallest >= 0x4000)); then
    printf 'ok       %s: %d LOAD segments, smallest alignment 0x%x\n' "$label" "$count" "$smallest"
  else
    printf 'failed   %s: a LOAD segment is aligned to 0x%x, below 16 KB (0x4000)\n' "$label" "$smallest" >&2
    failed=1
  fi
}

check_apk() {
  local apk=$1 tmp so libs=()
  tmp=$(mktemp -d)
  # shellcheck disable=SC2064 # expand now: the folder is this call's
  trap "rm -rf '$tmp'" RETURN
  unzip -q "$apk" 'lib/*' -d "$tmp" || true
  if [[ ! -d "$tmp/lib" ]]; then
    echo "failed   $(basename "$apk"): no native libraries (lib/) in the APK" >&2
    failed=1
    return
  fi
  local abis
  abis=$(cd "$tmp/lib" && find . -mindepth 1 -maxdepth 1 -type d | sed 's|^\./||' | LC_ALL=C sort | tr '\n' ' ')
  if [[ "$abis" == "arm64-v8a x86_64 " ]]; then
    echo "ok       $(basename "$apk"): ABI folders arm64-v8a, x86_64"
  else
    echo "failed   $(basename "$apk"): ABI folders are: ${abis:-none} (want exactly arm64-v8a x86_64)" >&2
    failed=1
  fi
  while IFS= read -r so; do libs+=("$so"); done < <(cd "$tmp" && find lib -name '*.so' | LC_ALL=C sort)
  for so in "${libs[@]}"; do
    check_so "$tmp/$so" "${so#lib/}"
  done
  local zipalign=${ANDROID_HOME:-}/build-tools/35.0.0/zipalign
  if [[ ! -x "$zipalign" ]]; then
    echo "failed   no zipalign at $zipalign (set ANDROID_HOME; build-tools 35.0.0)" >&2
    failed=1
  elif "$zipalign" -c -P 16 -v 4 "$apk" >/dev/null; then
    echo "ok       $(basename "$apk"): zipalign -c -P 16 passes"
  else
    echo "failed   $(basename "$apk"): zipalign -c -P 16 fails" >&2
    failed=1
  fi
}

for file in "$@"; do
  if [[ ! -f "$file" ]]; then
    echo "failed   $file: not a file" >&2
    failed=1
  elif [[ "$file" == *.apk ]]; then
    check_apk "$file"
  else
    check_so "$file" "$(basename "$(dirname "$file")")/$(basename "$file")"
  fi
done
exit "$failed"
