#!/usr/bin/env python3
"""Launch a locally packaged candidate with two synthetic enrolled owners.

Run inside a private Xvfb display with the archive directory and capture path.
The installer, launcher, CLI and shared status subscriber are the real programs.
"""
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
import json
import os
from pathlib import Path
import re
import socket
import subprocess
import sys
import tempfile
import threading
import time

archive, capture = map(lambda value: Path(value).resolve(), sys.argv[1:])
fixture = Path(__file__).with_name("42-source-layout.json")
layout = json.loads(fixture.read_text())
keys = layout["variants"][layout["default_variant"]]["keys"]
rows = max(key["row"] for key in keys) + 1
cols = max(key["col"] for key in keys) + 1
actions = ["No"] * (rows * cols)
labels = ["No"] * (rows * cols)
for n, key in enumerate(keys):
    name = chr(ord("A") + n % 26)
    index = key["row"] * cols + key["col"]
    actions[index] = {"Single": {"Key": {"Hid": name}}}
    labels[index] = name
keymap = dict(rows=rows, cols=cols, layers=1, labels=labels, actions=actions, layer_names=["Base"])

profile = "board-0123456789ab"
stop = threading.Event()
phase = "usb"
requests = []
guard = threading.Lock()


def wait_for(predicate, message):
    limit = time.monotonic() + 10
    while time.monotonic() < limit:
        value = predicate()
        if value:
            return value
        time.sleep(.05)
    raise AssertionError(message)


def snapshot(serial):
    active = phase
    return dict(connected=active != "offline", transport="usb" if active == "usb" else "ble",
                device="portajohn", owner_identity=serial, layer=0,
                session_generation={"usb": 1, "ble": 2, "offline": 2}[active])


def client(connection, serial):
    with connection, connection.makefile("rwb") as wire:
        command = wire.readline(256).decode().strip()
        with guard:
            requests.append((serial, command, phase))
        def send(value):
            wire.write(json.dumps(value).encode() + b"\n")
            wire.flush()
        try:
            if command == "watch":
                sent = None
                while not stop.is_set():
                    data = snapshot(serial)
                    if data != sent:
                        send(data)
                        sent = data
                    stop.wait(.05)
            elif command == "layout":
                send(dict(snapshot(serial), layout=layout, keymap=keymap))
            elif command == "status":
                send(snapshot(serial))
        except (BrokenPipeError, ConnectionResetError):
            pass


def owner(listener, serial, threads):
    while not stop.is_set():
        try:
            conn, _ = listener.accept()
        except TimeoutError:
            continue
        except OSError:
            if stop.is_set():
                return
            raise
        threads.submit(client, conn, serial)


with tempfile.TemporaryDirectory(prefix="tmk-rc-") as tmp, ExitStack() as stack:
    root = Path(tmp)
    home, data, config, runtime, bin_dir = (
        root / name for name in ("home", "data", "config", "run", "bin")
    )
    for path in (home, data, config, runtime, bin_dir):
        path.mkdir(mode=0o700)
    env = os.environ.copy()
    env.pop("TMK_RMK_SOCKET", None)
    env.pop("TMK_CLI", None)
    env.update(HOME=str(home), XDG_DATA_HOME=str(data), XDG_CONFIG_HOME=str(config),
               XDG_RUNTIME_DIR=str(runtime), PATH=f"{bin_dir}:/usr/bin:/bin:{env['PATH']}")
    stub = bin_dir / "systemctl"
    stub.write_text("""#!/bin/sh
test "$1" = --user || exit 90
case "$2" in
  daemon-reload|show-environment|is-active|is-enabled) exit 0 ;;
  show)
    template=tmk-rmk-owner.service
    case "$3" in *@*) template=tmk-rmk-owner@.service ;; esac
    printf 'FragmentPath=%s/systemd/user/%s\nDropInPaths=\nMainPID=%s\n' "$XDG_CONFIG_HOME" "$template" "$TMK_FIXTURE_OWNER_PID"
    ;;
  *) exit 90 ;;
esac
""")
    stub.chmod(0o700)
    env["TMK_FIXTURE_OWNER_PID"] = str(os.getpid())
    subprocess.run(["bash", str(archive / "install.sh"), "--from-dir", str(archive),
                    "--version", "v0.3.2", "--non-interactive"], env=env, check=True)
    install = data / "ticklemykeys/rmk/current"
    (config / "systemd/user/tmk-rmk-owner@.service").write_bytes(
        (install / "tmk-rmk-owner@.service").read_bytes()
    )
    registry = config / "ticklemykeys/rmk"
    registry.mkdir(parents=True, mode=0o700)
    (registry / "profiles").mkdir(mode=0o700)

    def enrollment(relative, value):
        path = registry / relative
        with os.fdopen(os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), "w") as stream:
            json.dump(value, stream)

    other = "rynk:fixture-spare"
    selected = "rynk:fixture-primary"
    for file, serial, alias in [("owner.json", other, None), (f"profiles/{profile}.json", selected, "PortaJohn fixture")]:
        value = dict(device="portajohn", owner_identity=serial, ble_id=json.dumps({"id": serial}))
        if alias is not None:
            value["alias"] = alias
        enrollment(file, value)
    enrollment("pinned.json", dict(profile_id=profile))
    app_bin = home / ".local/bin"
    schema = json.loads(subprocess.check_output([app_bin / "tmk", "schema", "--json"], env=env))
    assert {"find", "inventory", "config.layer-plan", "firmware.first-flash-plan"} <= {
        item["id"] for item in schema["operations"]
    }
    board_registry = json.loads(subprocess.check_output([app_bin / "tmk-rmk-owner", "list"], env=env))
    assert len(board_registry["profiles"]) == 2 and board_registry["pinned_profile"] == profile

    socket_dir = runtime / "tmk-rmk"
    socket_dir.mkdir(mode=0o700)
    threads = stack.enter_context(ThreadPoolExecutor(max_workers=8))
    listeners = []
    stack.callback(stop.set)
    for name, serial in [("status.sock", other), (f"{profile}.sock", selected)]:
        listener = stack.enter_context(socket.socket(socket.AF_UNIX))
        sock_path = socket_dir / name
        listener.bind(str(sock_path))
        sock_path.chmod(0o600)
        listener.listen()
        listener.settimeout(.1)
        listeners.append(threads.submit(owner, listener, serial, threads))
    app = subprocess.Popen([app_bin / "tmk-rmk"], env=env)
    try:
        wait_for(lambda: (selected, "layout", "usb") in requests, "No USB layout from the pinned owner")
        phase = "ble"
        wait_for(lambda: (selected, "layout", "ble") in requests, "No new layout after the owner switched to BLE")
        time.sleep(.4)
        tree = subprocess.check_output(["xwininfo", "-root", "-tree"], text=True)
        window = re.search(r"\b(0x[0-9a-f]+)\s+\"TMK · Device Workbench", tree)[1]
        subprocess.run(["import", "-window", window, str(capture)], check=True)
        phase = "offline"
        time.sleep(.4)
        subprocess.run(["import", "-window", window, str(capture.with_stem(capture.stem + "-offline"))], check=True)
        assert app.poll() is None
        assert all(serial == selected and command in {"layout", "watch"}
                   for serial, command, _ in requests), requests
        print("Installed native launcher selected only the pinned owner across USB, BLE and offline")
    finally:
        app.terminate()
        app.wait(timeout=5)
        stop.set()
        for server in listeners:
            server.result(timeout=5)
