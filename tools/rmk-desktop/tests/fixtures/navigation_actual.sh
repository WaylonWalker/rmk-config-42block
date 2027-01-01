#!/usr/bin/env bash
set -euo pipefail
bin="$1";backend="$2";socket="$3";fixtures="$4";proof="$5";log="$proof/events.txt"
"$bin" --backend "$backend" --socket "$socket" >"$proof/native.log" 2>&1 & app=$!
trap 'kill "$app" 2>/dev/null || true;wait "$app" 2>/dev/null || true' EXIT
sleep 6;win=$(xwininfo -root -tree | grep "TMK · Device Workbench" | awk '{print $1; exit}');test -n "$win"
xdotool windowsize --sync "$win" 1340 920;xdotool windowfocus --sync "$win"
click(){ local tag="$1" phrase="$2";shift 2;python3 "$fixtures/click_navigation_text.py" "$win" "$proof/$tag.png" "$phrase" "$@";sleep .6; }
check(){ import -window "$win" "$proof/$1.png";convert "$proof/$1.png" -resize 210% -colorspace Gray png:-|tesseract stdin stdout --psm 11 2>/dev/null >"$proof/$1.ocr";grep -Eqi "$2" "$proof/$1.ocr" || { cat "$proof/$1.ocr";return 1; }; }
click_coord(){ python3 -c 'import json,sys,subprocess,time;x,y=json.load(open(sys.argv[1]));subprocess.run(["xdotool","mousemove","--window",sys.argv[2],str(x),str(y)],check=True);time.sleep(.2);subprocess.run(["xdotool","click","1"],check=True)' "$proof/$1.png.click.json" "$win";sleep .3; }
xdotool key ctrl+shift+p;sleep 1
check palette "Type to find commands"
xdotool type jj;sleep .5;check immediate-search "No matching commands";xdotool key ctrl+a BackSpace;sleep .4
click shortcuts "Shortcuts"
check controller-preview "Controller navigation in focused command list"
click standard "Standard"
click vim "Vim-inspired" --popup-from "$proof/standard.png"
check vim-selected "Vim-inspired|J/K move"
click filter "Find an action";xdotool type "Show boards";sleep .5
check filtered "Show boards"
click record "Record shortcut";sleep .6;xdotool key ctrl+b;sleep .6
check remapped "Ctrl\+B"
check staged "Shortcut updated"
click save "Save shortcuts";check saved "Shortcuts saved"
python3 -c 'import json,os;d=json.load(open(os.environ["XDG_CONFIG_HOME"]+"/ticklemykeys/navigation-v1.json"));assert d["preset"]=="vim" and d["overrides"]["boards"]["key"]=="b" and d["overrides"]["boards"]["ctrl"]'
click_coord filter;xdotool key ctrl+a;xdotool type "Open command palette";sleep .5
click record-conflict "Record shortcut";sleep .6;xdotool key ctrl+b;sleep .6
check conflict "already assigned"
click_coord filter;xdotool key ctrl+a;xdotool type "View next layer";sleep .5
click record-next-layer "Record shortcut";sleep .6;xdotool key ctrl+Next;sleep .6
check layer-shortcut "Ctrl\+Page Down"
click save-layer "Save shortcuts";check layer-saved "Shortcuts saved"
python3 -c 'import json,os;d=json.load(open(os.environ["XDG_CONFIG_HOME"]+"/ticklemykeys/navigation-v1.json"));assert d["overrides"]["next_layer"]["key"]=="page_down" and d["overrides"]["next_layer"]["ctrl"]'
click commands "Commands"
# Native Tab traversal reaches existing list-focus control without pointer.
xdotool key Tab Return;sleep .6
check keyboard-list-focus "Navigation focus"
xdotool key Escape;sleep .4
# The custom host-only layer shortcut must act without a new owner request.
xdotool key ctrl+Next;sleep .6
check layer-next-visual "F1|F2|F3"
xdotool key ctrl+shift+p;sleep .5
xdotool type "Follow live layer";sleep .4;xdotool key Return;sleep .7
check layer-follow-live "L0 Base|Base"
! grep -Eq "\\bF[123]\\b" "$proof/layer-follow-live.ocr"
xdotool key ctrl+shift+p;sleep .5
xdotool type "View next keyboard layout";sleep .4;xdotool key Return;sleep .7
check layout-next-visual "Offset"
xdotool key ctrl+shift+p;sleep .5
xdotool type "View previous keyboard layout";sleep .4;xdotool key Return;sleep .7
check layout-previous-visual "Default"
xdotool key ctrl+shift+p;sleep .5
xdotool type jj;sleep .5
check text-is-not-nav "No matching commands"
xdotool key ctrl+a;xdotool type "Typing practice";sleep .5
xdotool key Return;sleep 1
check practice "Typing practice|Practice"
xdotool key ctrl+shift+p;sleep .5
check practice-protected "Typing practice|Practice"
! grep -Eqi "Find a command|Focus command list" "$proof/practice-protected.ocr"
! grep -q "^unexpected-request" "$log"
kill -0 "$app"
