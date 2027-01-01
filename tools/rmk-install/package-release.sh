#!/usr/bin/env bash
# Build a release archive from two already-built, locked native ELF binaries.
set -euo pipefail
export LC_ALL=C
(( $#==6 )) || { echo 'Usage: package-release.sh VERSION SOURCE_SHA STATUS_BIN DESKTOP_BIN OUT_DIR NOTICES_FILE' >&2; exit 2; }
version=$1; revision=$2; status=$3; desktop=$4; out=$5; notices=$6
[[ $version =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ && $revision =~ ^[0-9a-f]{40}$ ]] || { echo 'Invalid release metadata' >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../.." && pwd)
for binary in "$status" "$desktop"; do
  [[ -x $binary ]] && readelf -h "$binary" | grep -Eq 'Machine:.*(X86-64|x86-64|Advanced Micro Devices X86-64)' || { echo "Not an executable Linux x86_64 ELF: $binary" >&2; exit 1; }
done
# Keep fixture builds out of stable packages. The feature is off by default;
# this defense-in-depth marker is compiled into its real test-only renderer.
for marker in TMK_STABLE_UI_PROOF ui-proof.json; do
  if grep -aFq -- "$marker" "$desktop"; then
    echo 'Refusing desktop built with native-fixture-proof in a release package' >&2
    exit 1
  fi
done
glibc_min=$({ readelf --version-info "$status"; readelf --version-info "$desktop"; } | grep -oE 'GLIBC_[0-9]+\.[0-9]+' | sed 's/^GLIBC_//' | sort -Vu | tail -n1)
[[ $glibc_min =~ ^[0-9]+\.[0-9]+$ ]] || { echo 'Cannot determine glibc minimum' >&2; exit 1; }
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
mkdir -p "$out"; out=$(cd "$out" && pwd)
archive=rmk-tools-$version-linux-x86_64.tar.gz
manifest=manifest-$version-linux-x86_64.json
[[ ! -e $out/$archive && ! -e $out/$archive.sha256 && ! -e $out/$manifest && ! -e $out/install.sh ]] || { echo 'Refusing to overwrite release assets' >&2; exit 1; }
install -m 755 "$status" "$work/rmk-status"
install -m 755 "$desktop" "$work/rmk-desktop"
install -m 755 "$here/tmk-rmk" "$work/tmk-rmk"
install -m 755 "$here/tmk-rmk-owner" "$work/tmk-rmk-owner"
install -m 644 "$here/tmk-rmk-owner.service" "$work/tmk-rmk-owner.service"
install -m 644 "$here/tmk-rmk-owner@.service" "$work/tmk-rmk-owner@.service"
[[ -s $notices ]] || { echo "Missing dependency notices" >&2; exit 1; }
install -m 644 "$notices" "$work/THIRD_PARTY_NOTICES.txt"
install -m 644 "$here/README.md" "$work/README.md"
install -m 644 "$here/HOOKS.md" "$work/HOOKS.md"
install -m 644 "$repo/tools/rmk-status/waybar.jsonc" "$work/waybar.jsonc"
install -m 644 "$repo/tools/rmk-status/waybar.css" "$work/waybar.css"
printf '%s\n' "$version" > "$work/VERSION"
printf '%s\n' "$revision" > "$work/SOURCE_REVISION"
printf '%s\n' "$glibc_min" > "$work/GLIBC_MIN"
files=(rmk-status rmk-desktop tmk-rmk tmk-rmk-owner tmk-rmk-owner.service tmk-rmk-owner@.service VERSION SOURCE_REVISION GLIBC_MIN README.md HOOKS.md THIRD_PARTY_NOTICES.txt waybar.jsonc waybar.css)
# These are immutable existing release schemas; all later reviewed tools
# release packages carry the local CLI and same reviewed installer.
case "$version" in
  v0.1.0|v0.2.0|v0.3.0|v0.3.1) ;;
  *)
    install -m 755 "$here/tmk" "$work/tmk"
    install -m 644 "$here/install.sh" "$work/install.sh"
    install -m 644 "$here/UNIFIED-CLI.md" "$work/UNIFIED-CLI.md"
    # Bundled firmware helper is offline-only; do not include CI staging or
    # publication utilities in the native archive.
    firmware="$repo/tools/firmware-catalog"
    install -m 755 "$firmware/preflight.py" "$work/tmk-firmware"
    install -m 644 "$firmware/firmware_evidence.py" "$work/firmware_evidence.py"
    install -m 644 "$firmware/catalog-source.json" "$work/catalog-source.json"
    install -m 644 "$firmware/release-requests/tmk-firmware-2026.12.28.1.json" "$work/firmware-release-request.json"
    install -m 644 "$firmware/PREFLIGHT.md" "$work/FIRMWARE-PREFLIGHT.md"
    install -m 755 "$here/bootloader-discovery.py" "$work/tmk-bootloaders"
    install -m 644 "$here/BOOTLOADER-DISCOVERY.md" "$work/BOOTLOADER-DISCOVERY.md"
    install -m 755 "$firmware/first_flash_plan.py" "$work/tmk-first-flash-plan"
    install -m 644 "$firmware/FIRST-FLASH-PLAN.md" "$work/FIRST-FLASH-PLAN.md"
    install -m 644 "$here/skill_install.py" "$work/skill_install.py"
    install -m 644 "$here/SKILL-INSTALL.md" "$work/SKILL-INSTALL.md"
    install -m 644 "$here/keymap_inventory.py" "$work/keymap_inventory.py"
    install -m 644 "$here/KEYMAP-INVENTORY.md" "$work/KEYMAP-INVENTORY.md"
    files+=(keymap_inventory.py KEYMAP-INVENTORY.md skill_install.py SKILL-INSTALL.md tmk install.sh UNIFIED-CLI.md tmk-firmware firmware_evidence.py catalog-source.json firmware-release-request.json FIRMWARE-PREFLIGHT.md tmk-bootloaders BOOTLOADER-DISCOVERY.md tmk-first-flash-plan FIRST-FLASH-PLAN.md)
    ;;
esac
(cd "$work" && sha256sum "${files[@]}" > SHA256SUMS)
# Explicit regular-file names, no paths, links or build cache.
tar --format=ustar --owner=0 --group=0 --numeric-owner --mtime="@0" -czf "$out/$archive" -C "$work" "${files[@]}" SHA256SUMS
(cd "$out" && sha256sum "$archive" > "$archive.sha256")
read -r digest _ < "$out/$archive.sha256"
printf '{"manifest_schema":1,"hook_schema":1,"version":"%s","release_tag":"tmk-tools-%s","platform":"linux-x86_64","source_revision":"%s","archive":"%s","archive_sha256":"%s","glibc_min":"%s"}\n' "$version" "$version" "$revision" "$archive" "$digest" "$glibc_min" > "$out/$manifest"
# The public release and website both use the same reviewed installer source.
install -m 644 "$here/install.sh" "$out/install.sh"
printf 'Built %s (glibc >= %s), SHA256 %s\n' "$archive" "$glibc_min" "$digest"
