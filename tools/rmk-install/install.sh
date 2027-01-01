#!/usr/bin/env bash
# Tickle My Keys native RMK tools installer. Public release assets only.
set -euo pipefail
umask 077
VERSION_DEFAULT=v0.3.2
REPO=WaylonWalker/rmk-config-42block
UNIT=tmk-rmk-owner.service
PROFILE_UNIT=tmk-rmk-owner@.service
version=$VERSION_DEFAULT
yes=0 noninteractive=0 dryrun=0 uninstall=0 rollback=0 from_dir= expected_current=
managed_marker='# Managed by the ticklemykeys RMK installer'
usage() {
  cat <<'HELP'
Install TMK RMK Tools (Linux x86_64, glibc; user-level, no sudo).
  bash install.sh [--version v0.3.2] [--yes] [--non-interactive] [--dry-run]
  bash install.sh --uninstall
  bash install.sh --print-udev-rule
--version           Exact release, defaults to v0.3.2.
--yes               Explicitly allow backing up/replacing unmanaged same-name files.
--non-interactive   Refuse unmanaged-file replacement without --yes.
--expected-current Exact current version lease for local CLI management.
--from-dir DIR      Use an explicitly supplied local release archive + checksum.
--dry-run           Print the pinned plan without downloading or writing.
--rollback          Restore an exact previously installed version (requires lease).
--uninstall         Remove installer-owned launchers/service/current link; retain
                    release cache, backups and private enrollment.
--print-udev-rule   Print optional Linux USB instructions; do not run sudo.
HELP
}
udev_help() {
  cat <<'UDEV'
If USB discovery succeeds but Rynk cannot open the keyboard, apply this narrow
rule yourself (only TMK's 4c4b:4643 USB identity, logged-in desktop user):
printf '%s\n' 'SUBSYSTEM=="usb", ENV{DEVTYPE}=="usb_device", ATTR{idVendor}=="4c4b", ATTR{idProduct}=="4643", TAG+="uaccess"' | sudo tee /etc/udev/rules.d/70-tmk-rmk.rules >/dev/null
sudo udevadm control --reload-rules
Then unplug/reconnect the keyboard. The installer never changes system permissions.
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
    --expected-current) (($#>=2)) || fail "--expected-current needs vMAJOR.MINOR.PATCH"; expected_current=$2; shift;;
    --from-dir) (($#>=2)) || fail "--from-dir needs a directory"; from_dir=$2; shift;;
    --dry-run) dryrun=1;;
    --uninstall) uninstall=1;;
    --rollback) rollback=1;;
    *) fail "Unknown option $1 (see --help)";;
  esac
  shift
done
[[ $version =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail 'Version must be a stable vMAJOR.MINOR.PATCH.'
[[ -z $expected_current || $expected_current =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail 'Expected current must be exact stable version.'
if ((rollback)); then
  [[ -n $expected_current && $uninstall == 0 && $version != "$expected_current" ]] || fail 'Rollback requires exact previous/current versions.'
  [[ $(printf '%s\n%s\n' "$version" "$expected_current" | sort -V | head -n1) == "$version" ]] || fail 'Rollback requires an older version.'
  case "$version" in v0.1.0|v0.2.0|v0.3.0) fail 'Pre-v0.3.1 rollback is unsupported.';; esac
fi
(( EUID != 0 )) || fail 'Run as your normal desktop user, not root or sudo.'
[[ $(uname -s) == Linux && $(uname -m) == x86_64 ]] || fail 'Only Linux x86_64 is released. macOS, Windows, ARM and other platforms are unsupported.'
command -v realpath >/dev/null || fail 'Missing required command: realpath'
# Fail closed on desktop-entry reserved path characters. Ordinary absolute
# paths including spaces are supported; do not inject Desktop Entry fields.
safe_path(){
  [[ $1 =~ ^/[[:alnum:]_./\ -]+$ ]] && [[ $(realpath -m -- "$1") == "$1" ]] ||
    fail "Path must be canonical, absolute and use ordinary characters/spaces: $1"
}
[[ -n ${HOME:-} ]] || fail 'HOME is not set.'
data_home=${XDG_DATA_HOME:-$HOME/.local/share}
config_home=${XDG_CONFIG_HOME:-$HOME/.config}
safe_path "$HOME"; safe_path "$data_home"; safe_path "$config_home"
root=$data_home/ticklemykeys/rmk
bin=$HOME/.local/bin
apps=$data_home/applications
desktop=$apps/com.ticklemykeys.rmk.desktop
units=$config_home/systemd/user
unit_path=$units/$UNIT
profile_unit_path=$units/$PROFILE_UNIT
version_dir=$root/releases/$version
managed_names=(rmk-status rmk-desktop tmk-rmk tmk-rmk-owner)
# Legacy immutable archives predate the unified CLI. Do not infer a schema
# from attacker-controlled archive membership. A new exact version must
# carry both tmk and the reviewed local installer.
case "$version" in
  v0.1.0|v0.2.0|v0.3.0|v0.3.1) cli_schema=0 ;;
  *) cli_schema=1 ;;
esac
if ((uninstall || cli_schema)); then managed_names+=(tmk); fi
release_tag=tmk-tools-$version
archive=rmk-tools-$version-linux-x86_64.tar.gz
base=https://github.com/$REPO/releases/download/$release_tag

secure_dir(){
  safe_path "$1"
  [[ ! -L $1 ]] || fail "Refusing symlinked managed directory: $1"
  mkdir -p -- "$1"
  [[ -d $1 && ! -L $1 && $(stat -c %u -- "$1") == "$EUID" ]] || fail "Directory not owned by this user: $1"
  local mode; mode=$(stat -c %a -- "$1")
  [[ $mode =~ ^[0-7]+$ ]] && (( (8#$mode & 022)==0 )) || fail "Managed directory is group/world writable: $1"
}
owned_link(){ [[ -L $1 ]] && [[ $(readlink -- "$1") == "$root/current/$2" ]]; }
desktop_content(){
  if ((cli_schema)); then
    printf '%s\n[Desktop Entry]\nType=Application\nName=TMK · Tickle My Keys\nComment=Native keyboard management\nKeywords=TMK;Tickle My Keys;Keyboard;\nExec="%s/tmk" gui\nTerminal=false\nCategories=Settings;\n' "$managed_marker" "$bin"
  else
    previous_desktop_content
  fi
}
previous_desktop_content(){
  printf '%s\n[Desktop Entry]\nType=Application\nName=TMK · Tickle My Keys (RMK Workbench)\nComment=Native keyboard management\nKeywords=TMK;Tickle My Keys;RMK;Keyboard;\nExec="%s/tmk-rmk"\nTerminal=false\nCategories=Settings;\n' "$managed_marker" "$bin"
}
legacy_desktop_content(){
  printf '%s\n[Desktop Entry]\nType=Application\nName=Tickle My Keys · RMK Workbench\nComment=Native keyboard management\nExec="%s/tmk-rmk"\nTerminal=false\nCategories=Settings;\n' "$managed_marker" "$bin"
}
canonical_desktop_content(){
  local saved=$cli_schema; cli_schema=1; desktop_content; cli_schema=$saved
}
matches_desktop(){ [[ -f $1 && ! -L $1 ]] && { cmp -s "$1" <(canonical_desktop_content) || cmp -s "$1" <(previous_desktop_content) || cmp -s "$1" <(legacy_desktop_content); }; }
current_desktop(){ [[ -f $desktop && ! -L $desktop ]] && cmp -s "$desktop" <(desktop_content); }
legacy_desktop(){ [[ -f $desktop && ! -L $desktop ]] && cmp -s "$desktop" <(legacy_desktop_content); }
owned_desktop(){ matches_desktop "$desktop"; }
owned_unit(){ [[ -f $unit_path && ! -L $unit_path && -f $root/current/$UNIT ]] && cmp -s "$unit_path" "$root/current/$UNIT"; }
systemd_user_available(){ command -v systemctl >/dev/null && systemctl --user show-environment >/dev/null 2>&1; }

work= stage= lock_dir= backup= old_current= link_tmp= desktop_tmp= unit_tmp=
transaction=0 current_touched=0 desktop_written=0 unit_written=0 lock_held=0 legacy_link_removed=0
new_links=(); moved_paths=()
cleanup(){
  local rc=$?
  set +e
  if ((transaction && rc)); then
    printf 'Install interrupted; restoring prior launchers/current link.\n' >&2
    if ((current_touched)) && [[ -L $root/current && $(readlink -- "$root/current") == "releases/$version" ]]; then
      if [[ -n $old_current ]]; then
        local rollback_link; rollback_link=$(mktemp -d "$root/.rollback.XXXXXX")
        if [[ -n $rollback_link ]]; then
          ln -s "$old_current" "$rollback_link/link" && mv -Tf -- "$rollback_link/link" "$root/current"
          rmdir "$rollback_link" 2>/dev/null || true
        fi
      else rm -- "$root/current"
      fi
    fi
    if ((legacy_link_removed)) && [[ ! -e $bin/tmk && ! -L $bin/tmk ]]; then ln -s -- "$root/current/tmk" "$bin/tmk"; fi
    for name in "${new_links[@]}"; do
      if owned_link "$bin/$name" "$name"; then rm -- "$bin/$name"; fi
    done
    if ((desktop_written)) && current_desktop; then rm -- "$desktop"; fi
    if [[ -n $work && -f $work/previous-desktop && ! -L $work/previous-desktop && ! -e $desktop && ! -L $desktop ]] && matches_desktop "$work/previous-desktop"; then
      mv -- "$work/previous-desktop" "$desktop"
    fi
    if ((unit_written)) && [[ -f $unit_path && ! -L $unit_path ]] && cmp -s "$unit_path" "$version_dir/$UNIT"; then rm -- "$unit_path"; fi
    if [[ -n $work && -f $work/previous-unit && ! -e $unit_path && ! -L $unit_path ]]; then
      mv -- "$work/previous-unit" "$unit_path"
    fi
    for path in "${moved_paths[@]}"; do
      if [[ ! -e $path && ! -L $path ]]; then mv -- "$backup/$(basename "$path")" "$path"
      else printf 'Original file retained in backup (destination changed): %s\n' "$backup/$(basename "$path")" >&2
      fi
    done
    if [[ -n $backup ]]; then rmdir "$backup" 2>/dev/null || printf 'Recovery backup retained at %s\n' "$backup" >&2; fi
  fi
  [[ -z $desktop_tmp ]] || rm -f -- "$desktop_tmp"
  [[ -z $unit_tmp ]] || rm -f -- "$unit_tmp"
  [[ -z $link_tmp ]] || { rm -f -- "$link_tmp/link"; rmdir "$link_tmp" 2>/dev/null || true; }
  [[ -z $stage ]] || rm -rf -- "$stage"
  [[ -z $work ]] || rm -rf -- "$work"
  if ((lock_held)); then rmdir "$lock_dir" 2>/dev/null || true; fi
  exit "$rc"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
acquire_lock(){
  secure_dir "$data_home"
  secure_dir "$data_home/ticklemykeys"
  secure_dir "$root"
  lock_dir=$root/.install-lock
  (umask 077; mkdir -- "$lock_dir") || fail "Another install/uninstall may be running. Inspect the lock (do not blindly remove): $lock_dir"
  lock_held=1
  # The CLI's preflight read is only advisory; the current version lease
  # is checked under this same installer lock before mutation/download.
  if [[ -n $expected_current ]]; then
    [[ -L $root/current && $(readlink -- "$root/current") == "releases/$expected_current" ]] ||
      fail 'Current tools version changed since CLI confirmation; recheck and approve again.'
  fi
}

if ((uninstall)); then
  [[ -z $from_dir ]] || fail '--uninstall does not accept --from-dir.'
  if ((dryrun)); then printf 'Would remove owned launchers/service/current link; retain release cache at %s.\n' "$root"; exit 0; fi
  acquire_lock
  for d in "$root/releases" "$bin" "$apps" "$config_home" "$config_home/systemd" "$units"; do
    if [[ -e $d || -L $d ]]; then secure_dir "$d"; fi
  done
  if [[ -L $root/current ]]; then
    old_current=$(readlink -- "$root/current")
    [[ $old_current =~ ^releases/v[0-9]+\.[0-9]+\.[0-9]+$ && -d $root/$old_current && ! -L $root/$old_current ]] || fail 'Current release target is unmanaged; inspect it before uninstall.'
    secure_dir "$root/$old_current"
  fi
  # Profile template is installed only on explicit new-board start by the
  # helper. Refuse removing launchers while any profile unit cannot be safely
  # disabled; never stop a foreign effective unit or remove unmanaged files.
  if [[ -e $profile_unit_path || -L $profile_unit_path ]]; then
    [[ -f $profile_unit_path && ! -L $profile_unit_path && -f $root/current/$PROFILE_UNIT ]] &&
      cmp -s "$profile_unit_path" "$root/current/$PROFILE_UNIT" || fail 'Profile service template is unmanaged; inspect it before uninstall.'
    systemd_user_available || fail 'User manager unavailable; disable enrolled profile owners before uninstall.'
    profile_json=$("$root/current/tmk-rmk-owner" list) || fail 'Cannot inspect managed board profiles.'
    profile_ids=$(python3 -c 'import json,sys,re; d=json.load(sys.stdin); assert not d.get("error"); ids=[p["profile_id"] for p in d["profiles"] if p["profile_id"]!="default"]; assert all(re.fullmatch(r"board-[0-9a-f]{12}",x) for x in ids); print("\\n".join(ids))' <<<"$profile_json") || fail 'Cannot verify board profile registry.'
    # Refuse any active instance not represented by the private registry.
    active_instances=$(systemctl --user list-units --type=service --state=active,activating,deactivating --no-legend --plain 'tmk-rmk-owner@*.service') || fail 'Cannot inspect active profile services.'
    while read -r instance _; do
      [[ -n $instance ]] || continue
      [[ $instance =~ ^tmk-rmk-owner@(board-[0-9a-f]{12})\.service$ ]] &&
        grep -Fxq "${BASH_REMATCH[1]}" <<<"$profile_ids" || fail 'Unexpected active profile service; nothing removed.'
    done <<<"$active_instances"
    # Preflight all effective instances before disabling any managed profile.
    while IFS= read -r pid; do
      [[ -n $pid ]] || continue
      instance="tmk-rmk-owner@$pid.service"
      properties=$(systemctl --user show "$instance" --property=FragmentPath --property=DropInPaths 2>/dev/null) || fail 'Cannot verify profile unit.'
      grep -q '^FragmentPath=' <<<"$properties" && grep -q '^DropInPaths=' <<<"$properties" || fail 'Incomplete profile unit metadata.'
      fragment=$(sed -n 's/^FragmentPath=//p' <<<"$properties")
      dropins=$(sed -n 's/^DropInPaths=//p' <<<"$properties")
      [[ -z $dropins && $fragment == "$profile_unit_path" ]] || fail 'Profile effective unit shadowed or has drop-ins; nothing removed.'
    done <<<"$profile_ids"
    while IFS= read -r pid; do
      [[ -n $pid ]] || continue
      result=$("$root/current/tmk-rmk-owner" disable --profile "$pid") || fail 'Could not disable a managed board profile.'
      python3 -c 'import json,sys; d=json.load(sys.stdin); assert not d.get("error") and not d["active"] and not d["enabled"]' <<<"$result" || fail 'Profile disable not verified; launchers retained.'
    done <<<"$profile_ids"
    # Refuse an unexpected enabled instance not represented by the registry.
    for link in "$units/default.target.wants"/tmk-rmk-owner@board-*.service; do
      [[ ! -e $link && ! -L $link ]] || fail 'An enabled profile instance remains; inspect it before uninstall.'
    done
    rm -- "$profile_unit_path"
    systemctl --user daemon-reload || true
  fi
  # Stop/disable only our byte-identical unit, never a manually created owner.
  if owned_unit; then
    if systemd_user_available; then
      systemctl --user daemon-reload || fail 'Could not reload user service metadata; nothing removed.'
      properties=$(systemctl --user show "$UNIT" --property=FragmentPath --property=DropInPaths 2>/dev/null) || fail 'Cannot verify effective user service; nothing removed.'
      grep -q '^FragmentPath=' <<<"$properties" && grep -q '^DropInPaths=' <<<"$properties" || fail 'Incomplete effective unit metadata; nothing removed.'
      fragment=$(sed -n 's/^FragmentPath=//p' <<<"$properties")
      dropins=$(sed -n 's/^DropInPaths=//p' <<<"$properties")
      if [[ -n $dropins || $fragment != "$unit_path" ]]; then
        fail 'Effective user unit is shadowed, not resolved, or has drop-ins; no service or launchers were removed. Inspect the override first.'
      fi
      systemctl --user disable --now "$UNIT" || fail 'Could not disable the managed user service; fix it and retry uninstall.'
    fi
    rm -- "$unit_path"
    wants=$units/default.target.wants/$UNIT
    if [[ -L $wants ]]; then
      target=$(readlink -- "$wants")
      if [[ $target == "$unit_path" || $target == "../$UNIT" ]]; then rm -- "$wants"; fi
    fi
    if systemd_user_available; then systemctl --user daemon-reload || true; fi
  elif [[ -e $unit_path || -L $unit_path ]]; then
    printf 'User-modified/unmanaged service retained: %s\n' "$unit_path" >&2
  fi
  for name in "${managed_names[@]}"; do
    if owned_link "$bin/$name" "$name"; then rm -- "$bin/$name"; fi
  done
  if owned_desktop; then rm -- "$desktop"; fi
  if [[ -L $root/current && $(readlink -- "$root/current") =~ ^releases/v[0-9]+\.[0-9]+\.[0-9]+$ && -f $root/current/archive.sha256 ]]; then rm -- "$root/current"; fi
  printf 'Removed installer-owned launchers/service. Release cache/backups retained at %s; enrollment retained in %s/ticklemykeys/rmk.\n' "$root" "$config_home"
  exit 0
fi

glibc=$(getconf GNU_LIBC_VERSION 2>/dev/null || true)
[[ $glibc =~ ^glibc[[:space:]]+([0-9]+\.[0-9]+)$ ]] ||
  fail 'This release needs glibc Linux; musl/Alpine is not supported.'
glibc_version=${BASH_REMATCH[1]}
for cmd in curl sha256sum tar mktemp sort awk readlink install mv ldd python3 stat realpath; do
  [[ -n $from_dir && $cmd == curl ]] || command -v "$cmd" >/dev/null || fail "Missing required command: $cmd"
done
if ((dryrun)); then
  printf 'Install %s for linux-x86_64 (glibc %s)\n' "$version" "$glibc_version"
  printf 'Source: %s/%s\nInstall: %s/current -> %s\nLaunchers: %s and %s\nOptional disabled user service: %s\n' "$base" "$archive" "$root" "$version_dir" "$bin" "$desktop" "$unit_path"
  exit 0
fi
acquire_lock
secure_dir "$root/releases"
secure_dir "$bin"
secure_dir "$apps"
secure_dir "$config_home"
secure_dir "$config_home/systemd"
secure_dir "$units"
[[ ! -e $root/current || -L $root/current ]] || fail "Unmanaged current path: $root/current"
if [[ -L $root/current ]]; then
  old_current=$(readlink -- "$root/current")
  [[ $old_current =~ ^releases/v[0-9]+\.[0-9]+\.[0-9]+$ ]] || fail 'Unmanaged current symlink.'
  [[ -d $root/$old_current && ! -L $root/$old_current ]] || fail 'Current release target is missing or symlinked.'
  secure_dir "$root/$old_current"
fi

if ((rollback)); then
  [[ -d $version_dir && ! -L $version_dir && -f $version_dir/archive.sha256 ]] || fail 'Rollback requires a previously installed release.'
  secure_dir "$version_dir"
fi
# Inspect all existing launchers before downloading or changing any launcher.
unmanaged=()
if ((!cli_schema && !rollback)) && owned_link "$bin/tmk" tmk; then
  fail 'Uninstall unified CLI tools explicitly before installing a legacy archive.'
fi
for name in "${managed_names[@]}"; do
  path=$bin/$name
  if [[ -e $path || -L $path ]]; then
    [[ ! -d $path || -L $path ]] || fail "Refusing to replace a directory: $path"
    owned_link "$path" "$name" || unmanaged+=("$path")
  fi
done
for path in "$desktop" "$unit_path"; do
  if [[ -e $path || -L $path ]]; then
    [[ ! -d $path || -L $path ]] || fail "Refusing to replace a directory: $path"
    if [[ $path == "$desktop" ]]; then owned_desktop || unmanaged+=("$path")
    else owned_unit || unmanaged+=("$path"); fi
  fi
done
if ((${#unmanaged[@]} && !yes)); then
  printf 'TMK will back up these existing unmanaged files before replacing them:\n' >&2
  printf '  %s\n' "${unmanaged[@]}" >&2
  if ((noninteractive)) || [[ ! -t 2 ]]; then fail 'Pass --yes only if you approve these backups/replacements.'; fi
  read -r -p 'Continue? [y/N] ' answer </dev/tty || fail 'No approval received.'
  [[ $answer == y || $answer == Y || $answer == yes ]] || fail 'Cancelled; no launchers changed.'
fi

work=$(mktemp -d)
if [[ -n $from_dir ]]; then
  cp -- "$from_dir/$archive" "$from_dir/$archive.sha256" "$work/"
else
  curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' --tlsv1.2 --retry 2 --connect-timeout 10 --max-time 180 "$base/$archive" -o "$work/$archive" ||
    fail "Public release $release_tag not available. No launchers installed."
  curl --fail --silent --show-error --location --proto '=https' --proto-redir '=https' --tlsv1.2 --retry 2 --connect-timeout 10 --max-time 180 "$base/$archive.sha256" -o "$work/$archive.sha256"
fi
read -r digest filename extra < "$work/$archive.sha256" || fail 'Invalid archive checksum file.'
[[ $digest =~ ^[[:xdigit:]]{64}$ && $filename == "$archive" && -z ${extra:-} ]] || fail 'Unexpected archive checksum format.'
printf '%s  %s\n' "$digest" "$work/$archive" | sha256sum -c - >/dev/null || fail 'Archive SHA256 mismatch.'

# Exact file allowlist. Extract content only to private staging files, never
# extract archive paths, links, permissions or owners into the filesystem.
files=(rmk-status rmk-desktop tmk-rmk tmk-rmk-owner "$UNIT" "$PROFILE_UNIT" VERSION SOURCE_REVISION GLIBC_MIN README.md HOOKS.md THIRD_PARTY_NOTICES.txt waybar.jsonc waybar.css SHA256SUMS)
if ((cli_schema)); then files+=(keymap_inventory.py KEYMAP-INVENTORY.md skill_install.py SKILL-INSTALL.md tmk install.sh UNIFIED-CLI.md tmk-firmware firmware_evidence.py catalog-source.json firmware-release-request.json FIRMWARE-PREFLIGHT.md tmk-bootloaders BOOTLOADER-DISCOVERY.md tmk-first-flash-plan FIRST-FLASH-PLAN.md); fi
tar -tzf "$work/$archive" | LC_ALL=C sort > "$work/actual"
# The immutable first release predates profile templates. Keep its exact
# legacy allowlist, but never downgrade a profile-enabled installation to a
# helper that cannot manage its instances.
if [[ $version == v0.1.0 ]] && ! grep -Fxq "$PROFILE_UNIT" "$work/actual"; then
  [[ ! -e $profile_unit_path && ! -L $profile_unit_path ]] || fail 'Disable and uninstall profile-enabled tools before installing the legacy release.'
  legacy_files=()
  for name in "${files[@]}"; do [[ $name == "$PROFILE_UNIT" ]] || legacy_files+=("$name"); done
  files=("${legacy_files[@]}")
fi
printf '%s\n' "${files[@]}" | LC_ALL=C sort > "$work/expected"
cmp -s "$work/expected" "$work/actual" || fail 'Unexpected archive contents, paths or duplicate members.'
tar -tvzf "$work/$archive" | awk 'substr($1,1,1)!="-" {bad=1} END {exit bad}' || fail 'Archive members must all be regular files.'
stage=$(mktemp -d "$root/releases/.stage.XXXXXX")
for name in "${files[@]}"; do tar -xOzf "$work/$archive" "$name" > "$stage/$name"; done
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
chmod 755 "$stage/rmk-status" "$stage/rmk-desktop" "$stage/tmk-rmk" "$stage/tmk-rmk-owner"
if ((cli_schema)); then chmod 755 "$stage/tmk" "$stage/tmk-firmware" "$stage/tmk-bootloaders" "$stage/tmk-first-flash-plan"; chmod 644 "$stage/install.sh"; fi
for name in rmk-status rmk-desktop; do
  deps=$(ldd "$stage/$name" 2>&1) || fail "Cannot inspect $name runtime libraries: $deps"
  if grep -q 'not found' <<<"$deps"; then printf '%s\n' "$deps" >&2; fail 'Missing native runtime libraries; see documented distro packages.'; fi
done
printf '{"manifest_schema":1,"hook_schema":1,"version":"%s","release_tag":"%s","platform":"linux-x86_64","source_revision":"%s","archive_sha256":"%s","glibc_min":"%s"}\n' \
  "$version" "$release_tag" "$source_rev" "$digest" "$min_glibc" > "$stage/manifest.json"
printf '%s\n' "$digest" > "$stage/archive.sha256"

# Refuse same-version local changes. A release cache is retained on rollback.
if [[ -e $version_dir || -L $version_dir ]]; then
  [[ -d $version_dir && ! -L $version_dir && -f $version_dir/archive.sha256 ]] || fail "Unmanaged release directory: $version_dir"
  secure_dir "$version_dir"
  [[ $(cat "$version_dir/archive.sha256") == "$digest" ]] || fail "Version $version already exists with different digest."
  for name in "${files[@]}" manifest.json archive.sha256; do
    [[ -f $version_dir/$name && ! -L $version_dir/$name ]] && cmp -s "$stage/$name" "$version_dir/$name" || fail "Local cached release differs: $name"
  done
  for name in "${managed_names[@]}"; do [[ -x $version_dir/$name ]] || fail 'Cached executable permission missing.'; done
  if ((cli_schema)); then [[ -x $version_dir/tmk-firmware && -x $version_dir/tmk-bootloaders && -x $version_dir/tmk-first-flash-plan ]] || fail 'Cached firmware helper permission missing.'; fi
else
  mv -T -- "$stage" "$version_dir"; stage=
fi
# Existing per-profile templates are installed only by explicit enrollment.
# Refuse a changed template rather than leaving enrolled owners inconsistent.
if [[ -e $profile_unit_path || -L $profile_unit_path ]]; then
  [[ -f $profile_unit_path && ! -L $profile_unit_path && -f $version_dir/$PROFILE_UNIT ]] &&
    cmp -s "$profile_unit_path" "$version_dir/$PROFILE_UNIT" || fail 'Installed profile template differs; inspect before switching versions.'
fi
# Transaction: retain previous unit and user backups until all launchers and
# the current symlink have successfully switched.
transaction=1
if owned_unit; then cp -p -- "$unit_path" "$work/previous-unit"; fi
if owned_desktop; then
  cp -pP -- "$desktop" "$work/previous-desktop"
  matches_desktop "$work/previous-desktop" && cmp -s "$work/previous-desktop" "$desktop" && owned_desktop || fail 'Managed desktop entry changed during snapshot.'
fi
if ((${#unmanaged[@]})); then
  backup=$(mktemp -d "$root/backup.XXXXXX")
  for path in "${unmanaged[@]}"; do
    mv -- "$path" "$backup/$(basename "$path")"; moved_paths+=("$path")
  done
fi
for name in "${managed_names[@]}"; do
  if ! owned_link "$bin/$name" "$name"; then
    ln -s -- "$root/current/$name" "$bin/$name"; new_links+=("$name")
  fi
done
link_tmp=$(mktemp -d "$root/.current.XXXXXX")
ln -s "releases/$version" "$link_tmp/link"
current_touched=1
mv -Tf -- "$link_tmp/link" "$root/current"; rmdir "$link_tmp"; link_tmp=
if ! current_desktop; then
  if [[ -e $desktop || -L $desktop ]]; then
    [[ -f $work/previous-desktop && ! -L $work/previous-desktop && ! -L $desktop ]] && cmp -s "$work/previous-desktop" "$desktop" || fail 'Desktop entry changed during installation.'
  fi
  desktop_tmp=$(mktemp "$apps/.tmk-rmk.XXXXXX"); desktop_content > "$desktop_tmp"
  chmod 644 "$desktop_tmp"; desktop_written=1
  mv -Tf -- "$desktop_tmp" "$desktop"; desktop_tmp=
fi
if ! owned_unit; then
  if [[ -e $unit_path || -L $unit_path ]]; then
    [[ -f $work/previous-unit && ! -L $unit_path ]] && cmp -s "$work/previous-unit" "$unit_path" || fail 'User service changed during installation.'
  fi
  unit_tmp=$(mktemp "$units/.tmk-rmk.XXXXXX"); install -m 644 "$version_dir/$UNIT" "$unit_tmp"
  unit_written=1; mv -Tf -- "$unit_tmp" "$unit_path"; unit_tmp=
fi
# Legacy rollback cannot provide a unified CLI. Only remove our exact
# owned launcher after all other transactional operations have succeeded.
if ((rollback && !cli_schema)) && owned_link "$bin/tmk" tmk; then legacy_link_removed=1; rm -- "$bin/tmk"; fi
transaction=0
if [[ -n $backup ]]; then printf 'Previous unmanaged files backed up at %s\n' "$backup"; fi
if ((cli_schema)); then
  printf 'Installed TMK %s.\nLaunch: tmk gui (or open TMK in your application menu).\nHelp: tmk --help  |  Updates: tmk update --check\n' "$version"
  case ":$PATH:" in *":$bin:"*) ;; *) printf 'Add %s to PATH to use tmk, or run "%s/tmk" gui.\n' "$bin" "$bin" >&2;; esac
else
  printf 'Installed TMK RMK Tools %s.\nLaunch: %s/tmk-rmk\n' "$version" "$bin"
fi
if [[ -n $old_current && $old_current != "releases/$version" ]]; then
  printf 'Running owners were left untouched. Restart an explicitly selected owner in Workbench after relaunch.\n'
fi
printf 'Read-only by default. First launch can guide explicit physical board enrollment; the owner service is installed but never enabled automatically.\n'
printf 'Waybar and agent hooks: %s/current/{waybar.jsonc,waybar.css,HOOKS.md}\n' "$root"
printf 'Optional USB permissions: rerun install.sh --print-udev-rule.\n'
