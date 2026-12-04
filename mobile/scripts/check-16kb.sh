#!/usr/bin/env bash
# Checks native libraries load on Android devices with 16 KB memory pages (required for apps
# targeting Android 15 on Google Play).
#
#   mobile/scripts/check-16kb.sh <apk>...   every lib/*/*.so in the APK, the ABI folders, and zipalign
#   mobile/scripts/check-16kb.sh <aar>...   every jni/*/*.so in the AAR, and the ABI folders
#   mobile/scripts/check-16kb.sh <so>...    a library on its own (mobile/scripts/build-android.sh uses this)
#
# A library passes when every ELF LOAD segment is aligned to at least 0x4000. An APK or AAR
# also needs exactly the arm64-v8a and x86_64 folders, each with at least one library. An APK
# also needs its uncompressed libraries aligned to 16 KB inside the zip (`zipalign -c -P 16`).
# Needs ANDROID_NDK_HOME (llvm-readelf) and, for an APK, ANDROID_HOME (build-tools 35.0.0
# zipalign).
set -euo pipefail

if (($# == 0)); then
  echo "usage: mobile/scripts/check-16kb.sh <apk|aar|so>..." >&2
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

# check_archive <apk|aar> <folder>: the libraries under <folder>/ (lib for an APK, jni for an
# AAR), their ABI folders, and for an APK zipalign.
check_archive() {
  local archive=$1 dir=$2 name tmp so rc abi count libs=()
  name=$(basename "$archive")
  tmp=$(mktemp -d)
  # shellcheck disable=SC2064 # expand now: the folder is this call's
  trap "rm -rf '$tmp'" RETURN
  # unzip exits 11 when nothing matched (no libraries, reported below); anything else non-zero
  # is a damaged or unreadable archive.
  rc=0
  unzip -q "$archive" "$dir/*" -d "$tmp" || rc=$?
  if ((rc != 0 && rc != 11)); then
    echo "failed   $name: unzip exited $rc" >&2
    failed=1
    return
  fi
  if [[ ! -d "$tmp/$dir" ]]; then
    echo "failed   $name: no native libraries ($dir/) in it" >&2
    failed=1
    return
  fi
  local abis
  abis=$(cd "$tmp/$dir" && find . -mindepth 1 -maxdepth 1 -type d | sed 's|^\./||' | LC_ALL=C sort | tr '\n' ' ')
  if [[ "$abis" == "arm64-v8a x86_64 " ]]; then
    echo "ok       $name: ABI folders arm64-v8a, x86_64"
  else
    echo "failed   $name: ABI folders are: ${abis:-none} (want exactly arm64-v8a x86_64)" >&2
    failed=1
  fi
  for abi in $abis; do
    count=$(find "$tmp/$dir/$abi" -name '*.so' | wc -l | tr -d ' ')
    if [[ "$count" == 0 ]]; then
      echo "failed   $name: $dir/$abi holds no .so" >&2
      failed=1
    fi
  done
  while IFS= read -r so; do libs+=("$so"); done < <(cd "$tmp" && find "$dir" -name '*.so' | LC_ALL=C sort)
  # Guarded: an empty array is "unbound" under set -u on bash 3.2.
  if ((${#libs[@]} > 0)); then
    for so in "${libs[@]}"; do
      check_so "$tmp/$so" "${so#"$dir"/}"
    done
  fi
  if [[ "$dir" != lib ]]; then
    return
  fi
  local zipalign=${ANDROID_HOME:-}/build-tools/35.0.0/zipalign
  if [[ ! -x "$zipalign" ]]; then
    echo "failed   no zipalign at $zipalign (set ANDROID_HOME; build-tools 35.0.0)" >&2
    failed=1
  elif "$zipalign" -c -P 16 -v 4 "$archive" >/dev/null; then
    echo "ok       $name: zipalign -c -P 16 passes"
  else
    echo "failed   $name: zipalign -c -P 16 fails" >&2
    failed=1
  fi
}

for file in "$@"; do
  if [[ ! -f "$file" ]]; then
    echo "failed   $file: not a file" >&2
    failed=1
  elif [[ "$file" == *.apk ]]; then
    check_archive "$file" lib
  elif [[ "$file" == *.aar ]]; then
    check_archive "$file" jni
  else
    check_so "$file" "$(basename "$(dirname "$file")")/$(basename "$file")"
  fi
done
exit "$failed"
