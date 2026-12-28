#!/usr/bin/env bash
# Tickle My Keys native RMK tools installer. Public release assets only.
set -euo pipefail
VERSION_DEFAULT=v0.1.0
REPO=WaylonWalker/rmk-config-42block
version=$VERSION_DEFAULT
yes=0 noninteractive=0 dryrun=0 uninstall=0 from_dir=
managed_marker='# Managed by the ticklemykeys RMK installer'
usage() {
  cat <<'HELP'
Install TMK RMK Tools (Linux x86_64, glibc; user-level, no sudo).

  bash install.sh [--version v0.1.0] [--yes] [--non-interactive] [--dry-run]
  bash install.sh --uninstall
  bash install.sh --print-udev-rule

--version           Exact immutable release, defaults to v0.1.0.
--yes               Explicitly allow backing up/replacing unmanaged same-name files.
--non-interactive   Refuse unmanaged-file replacement without --yes.
--from-dir DIR      Use an explicitly provided local release archive + checksum.
--dry-run           Print the pinned install plan without downloading or writing.
--uninstall         Remove only installer-owned launchers and current link; retain
                    versioned release cache and any backups.
--print-udev-rule   Print optional Linux USB access instructions; do not run sudo.
HELP
}
udev_help() {
  cat <<'UDEV'
If USB discovery succeeds but Rynk cannot open the keyboard, apply this narrow
rule yourself (only TMK's 4c4b:4643 USB identity, logged-in desktop user):
printf '%s\n' 'SUBSYSTEM=="usb", ENV{DEVTYPE}=="usb_device", ATTR{idVendor}=="4c4b", ATTR{idProduct}=="4643", TAG+="uaccess"' | sudo tee /etc/udev/rules.d/70-tmk-rmk.rules >/dev/null
sudo udevadm control --reload-rules
Then unplug/reconnect the keyboard. No system permissions are changed by the installer.
UDEV
}
fail(){ printf 'TMK install: %s\n' "$*" >&2; exit 1; }
while (($#)); do
  case "$1" in
    --help|-h) usage; exit 0;;
    --print-udev-rule) udev_help; exit 0;;
    --version) (($#>=2)) || fail "--version needs vMAJOR.MINOR.PATCH"; version=$2; shift;;
    --yes) yes=1;;
    --non-interactive) noninteractive=1;;
    --from-dir) (($#>=2)) || fail "--from-dir needs a directory"; from_dir=$2; shift;;
    --dry-run) dryrun=1;;
    --uninstall) uninstall=1;;
    *) fail "Unknown option $1 (see --help)";;
  esac
  shift
done
[[ $version =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail 'Version must be a stable vMAJOR.MINOR.PATCH.'
[[ ${HOME:-} = /* ]] || fail 'HOME must be an absolute path.'
(( EUID != 0 )) || fail 'Run as your normal desktop user, not root or sudo.'
data_home=${XDG_DATA_HOME:-$HOME/.local/share}
[[ $data_home = /* ]] || fail 'XDG_DATA_HOME must be absolute.'
[[ $HOME != *$'\n'* && $HOME != *$'\r'* && $data_home != *$'\n'* && $data_home != *$'\r'* ]] || fail 'Paths may not contain line breaks.'
root=$data_home/ticklemykeys/rmk
bin=$HOME/.local/bin
apps=$data_home/applications
desktop=$apps/com.ticklemykeys.rmk.desktop
version_dir=$root/releases/$version
managed_names=(rmk-status rmk-desktop tmk-rmk)
release_tag=tmk-tools-$version
archive=rmk-tools-$version-linux-x86_64.tar.gz
base=https://github.com/$REPO/releases/download/$release_tag

owned_link(){
  [[ -L $1 ]] && [[ $(readlink -- "$1") == "$root/current/$2" ]]
}
desktop_content(){
  local exec_path=${bin//\\/\\\\}
  exec_path=${exec_path//\"/\\\"}; exec_path=${exec_path//\$/\\\$}; exec_path=${exec_path//\`/\\\`}; exec_path=${exec_path//%/%%}
  printf '%s\n[Desktop Entry]\nType=Application\nName=Tickle My Keys · RMK Workbench\nComment=Native keyboard management\nExec="%s/tmk-rmk"\nTerminal=false\nCategories=Settings;\n' "$managed_marker" "$exec_path"
}
owned_desktop(){
  [[ -f $desktop && ! -L $desktop ]] && cmp -s "$desktop" <(desktop_content)
}
if ((uninstall)); then
  [[ -z $from_dir ]] || fail '--uninstall does not accept --from-dir.'
  if ((dryrun)); then printf 'Would remove installer-owned links in %s and %s; leave release cache %s.\n' "$bin" "$desktop" "$root"; exit 0; fi
  for name in "${managed_names[@]}"; do
    if owned_link "$bin/$name" "$name"; then rm -- "$bin/$name"; fi
  done
  if owned_desktop; then rm -- "$desktop"; fi
  if [[ -L $root/current && $(readlink -- "$root/current") =~ ^releases/v[0-9]+\.[0-9]+\.[0-9]+$ && -f $root/current/archive.sha256 ]]; then rm -- "$root/current"; fi
  printf 'Removed installer-owned launchers. Release cache and backups retained at %s.\n' "$root"
  exit 0
fi

[[ $(uname -s) == Linux && $(uname -m) == x86_64 ]] ||
  fail 'Only Linux x86_64 is released. macOS, Windows, ARM and other platforms are unsupported.'
glibc=$(getconf GNU_LIBC_VERSION 2>/dev/null || true)
[[ $glibc =~ ^glibc[[:space:]]+([0-9]+\.[0-9]+)$ ]] ||
  fail 'This release needs glibc Linux; musl/Alpine is not supported.'
glibc_version=${BASH_REMATCH[1]}
for cmd in curl sha256sum tar mktemp sort awk readlink install mv ldd; do
  [[ -n $from_dir && $cmd == curl ]] || command -v "$cmd" >/dev/null || fail "Missing required command: $cmd"
done
if ((dryrun)); then
  printf 'Install %s for linux-x86_64 (glibc %s)\n' "$version" "$glibc_version"
  printf 'Source: %s/%s\nInstall: %s/current -> %s\nLaunchers: %s and %s\n' "$base" "$archive" "$root" "$version_dir" "$bin" "$desktop"
  exit 0
fi
[[ ! -e $root/current || -L $root/current ]] || fail "Unmanaged current path: $root/current"
if [[ -L $root/current ]]; then [[ $(readlink -- "$root/current") =~ ^releases/v[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail 'Unmanaged current symlink.'; fi

# Inspect all existing launchers before downloading or changing anything.
unmanaged=()
for name in "${managed_names[@]}"; do
  path=$bin/$name
  if [[ -e $path || -L $path ]]; then
    [[ ! -d $path || -L $path ]] || fail "Refusing to replace a directory: $path"
    owned_link "$path" "$name" || unmanaged+=("$path")
  fi
done
if [[ -e $desktop || -L $desktop ]]; then
  [[ ! -d $desktop || -L $desktop ]] || fail "Refusing to replace a directory: $desktop"
  owned_desktop || unmanaged+=("$desktop")
fi
if ((${#unmanaged[@]} && !yes)); then
  printf 'TMK will back up these existing unmanaged launcher files before replacing them:\n' >&2
  printf '  %s\n' "${unmanaged[@]}" >&2
  if ((noninteractive)) || [[ ! -t 2 ]]; then fail 'Pass --yes only if you approve these backups/replacements.'; fi
  read -r -p 'Continue? [y/N] ' answer </dev/tty || fail 'No approval received.'
  [[ $answer == y || $answer == Y || $answer == yes ]] || fail 'Cancelled; no files changed.'
fi

work=$(mktemp -d)
stage=
cleanup(){ [[ -z $stage ]] || rm -rf -- "$stage"; rm -rf -- "$work"; }
trap cleanup EXIT
if [[ -n $from_dir ]]; then
  cp -- "$from_dir/$archive" "$from_dir/$archive.sha256" "$work/"
else
  curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' --tlsv1.2 --retry 2 --connect-timeout 10 --max-time 180 "$base/$archive" -o "$work/$archive" ||
    fail "Public release $release_tag not available. No files installed."
  curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' --tlsv1.2 --retry 2 --connect-timeout 10 --max-time 180 "$base/$archive.sha256" -o "$work/$archive.sha256"
fi
read -r digest filename extra < "$work/$archive.sha256" || fail 'Invalid archive checksum file.'
[[ $digest =~ ^[[:xdigit:]]{64}$ && $filename == "$archive" && -z ${extra:-} ]] || fail 'Unexpected archive checksum format.'
printf '%s  %s\n' "$digest" "$work/$archive" | sha256sum -c - >/dev/null || fail 'Archive SHA256 mismatch.'

# Exact file allowlist. Extract content only to private staging files; never
# extract archive paths, links, permissions or owners into the filesystem.
files=(rmk-status rmk-desktop tmk-rmk VERSION SOURCE_REVISION GLIBC_MIN README.md HOOKS.md waybar.jsonc waybar.css SHA256SUMS)
printf '%s\n' "${files[@]}" | LC_ALL=C sort > "$work/expected"
tar -tzf "$work/$archive" | LC_ALL=C sort > "$work/actual"
cmp -s "$work/expected" "$work/actual" || fail 'Unexpected archive contents, paths or duplicate members.'
tar -tvzf "$work/$archive" | awk 'substr($1,1,1)!="-" {bad=1} END {exit bad}' || fail 'Archive members must all be regular files.'
mkdir -p -- "$root/releases" "$bin" "$apps"
stage=$(mktemp -d "$root/releases/.stage.XXXXXX")
for name in "${files[@]}"; do tar -xOzf "$work/$archive" "$name" > "$stage/$name"; done
# Only checksum trusted, expected filenames. No paths or shell interpretation.
awk 'NF!=2 || length($1)!=64 || $1 !~ /^[0-9a-fA-F]+$/ || $2 ~ /^[*]/ {exit 1} {print $2}' "$stage/SHA256SUMS" | LC_ALL=C sort > "$work/checksum-names" ||
  fail 'Malformed internal checksums.'
printf '%s\n' "${files[@]}" | grep -vx SHA256SUMS | LC_ALL=C sort > "$work/checksum-expected"
cmp -s "$work/checksum-names" "$work/checksum-expected" || fail 'Internal checksums list unexpected paths.'
(cd "$stage" && sha256sum -c SHA256SUMS >/dev/null) || fail 'Internal checksum mismatch.'
[[ $(cat "$stage/VERSION") == "$version" ]] || fail 'Archive version does not match requested release.'
source_rev=$(cat "$stage/SOURCE_REVISION"); min_glibc=$(cat "$stage/GLIBC_MIN")
[[ $source_rev =~ ^[0-9a-f]{40}$ && $min_glibc =~ ^[0-9]+\.[0-9]+$ ]] || fail 'Invalid release metadata.'
[[ $(printf '%s\n%s\n' "$min_glibc" "$glibc_version" | sort -V | head -n1) == "$min_glibc" ]] ||
  fail "Release needs glibc >= $min_glibc; this system has $glibc_version."
chmod 755 "$stage/rmk-status" "$stage/rmk-desktop" "$stage/tmk-rmk"
for name in rmk-status rmk-desktop; do
  deps=$(ldd "$stage/$name" 2>&1) || fail "Cannot inspect $name runtime libraries: $deps"
  if grep -q 'not found' <<<"$deps"; then printf '%s\n' "$deps" >&2; fail 'Missing native runtime libraries; see documented distro packages.'; fi
done
# Verified metadata for agent hooks; generated from the checked archive.
printf '{"manifest_schema":1,"hook_schema":1,"version":"%s","release_tag":"%s","platform":"linux-x86_64","source_revision":"%s","archive_sha256":"%s","glibc_min":"%s"}\n' \
  "$version" "$release_tag" "$source_rev" "$digest" "$min_glibc" > "$stage/manifest.json"
printf '%s\n' "$digest" > "$stage/archive.sha256"

# Immutable version directory; never replace an existing version with different bytes.
if [[ -e $version_dir || -L $version_dir ]]; then
  [[ -d $version_dir && ! -L $version_dir && -f $version_dir/archive.sha256 ]] || fail "Unmanaged release directory: $version_dir"
  [[ $(cat "$version_dir/archive.sha256") == "$digest" ]] || fail "Version $version already exists with different digest."
  # Recheck all installed release files before selecting them.
  for name in "${files[@]}" manifest.json archive.sha256; do
    [[ -f $version_dir/$name && ! -L $version_dir/$name ]] && cmp -s "$stage/$name" "$version_dir/$name" || fail "Local cached release differs: $name"
  done
  [[ -x $version_dir/rmk-status && -x $version_dir/rmk-desktop && -x $version_dir/tmk-rmk ]] || fail 'Cached binaries are not executable.'
else
  mv -T -- "$stage" "$version_dir"; stage=
fi
if ((${#unmanaged[@]})); then
  backup=$(mktemp -d "$root/backup.XXXXXX")
  for path in "${unmanaged[@]}"; do
    mv -- "$path" "$backup/$(basename "$path")"
  done
  printf 'Previous unmanaged launchers backed up at %s\n' "$backup"
fi
# All three symlinks point through one atomically switched release.
for name in "${managed_names[@]}"; do
  if ! owned_link "$bin/$name" "$name"; then ln -s -- "$root/current/$name" "$bin/$name"; fi
done
link_tmp=$(mktemp -d "$root/.current.XXXXXX")
ln -s "releases/$version" "$link_tmp/link"
mv -Tf -- "$link_tmp/link" "$root/current"; rmdir "$link_tmp"
# Desktop Exec uses a fully quoted absolute path, independent of GUI PATH.
desktop_tmp=$(mktemp "$apps/.tmk-rmk.XXXXXX")
desktop_content > "$desktop_tmp"
chmod 644 "$desktop_tmp"; mv -Tf -- "$desktop_tmp" "$desktop"
printf 'Installed TMK RMK Tools %s.\nLaunch: %s/tmk-rmk (or open Tickle My Keys · RMK Workbench in your application menu).\n' "$version" "$bin"
printf 'Read-only by default. Existing shared owner is used when its default socket exists; no background service or sudo action was installed.\n'
printf 'Waybar examples and agent hooks: %s/current/{waybar.jsonc,waybar.css,HOOKS.md}\n' "$root"
printf 'Optional USB permissions: rerun install.sh --print-udev-rule.\n'
