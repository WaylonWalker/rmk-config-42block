#!/usr/bin/env python3
"""No other variant or SAM runtime setting changed; only reserve layer capacity."""
import hashlib
import tomllib
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]
raw=(ROOT/"variants/tmk-sam.toml").read_bytes()
old=b"[keymap]\nlayers = 1\n"
new=b"[keymap]\nlayers = 4\n"
assert raw.count(new)==1
base=raw.replace(new,old)
expected="71f27ae3d4fd6c4fdc8454d9442608d2f4e8cbce"
assert hashlib.sha1(b"blob "+str(len(base)).encode()+b"\0"+base).hexdigest()==expected
cfg=tomllib.loads(raw.decode())
base_cfg=tomllib.loads(base.decode())
base_cfg["keymap"]["layers"]=4
assert cfg==base_cfg
assert len(cfg["keymap"]["layer"])==1
assert not cfg["storage"]["clear_storage"] and not cfg["storage"].get("clear_layout",False)
print("PASS: exact SAM0.4 variant unchanged except [keymap].layers=4; 1 defined base, 3 reserved transparent layers")
