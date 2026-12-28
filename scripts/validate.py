#!/usr/bin/env python3
"""Offline structural checks; does not substitute for compiling or testing firmware."""
import json, re, struct, tomllib
from pathlib import Path
from uf2 import encode, START, END, FAMILY
root=Path(__file__).resolve().parents[1]
d=tomllib.loads((root/'keyboard.toml').read_text())
migration=json.loads((root/'migration.json').read_text())
m=d['matrix']; l=d['layout']; k=d['keymap']; r=d['rmk']
assert len(m['row_pins'])==l['rows']==4
assert len(m['col_pins'])==l['cols']==12
assert len(set(m['row_pins']+m['col_pins']))==16
assert m['row2col'] is False
positions=[tuple(map(int,x)) for x in re.findall(r'\((\d+),(\d+)(?:,[LR])?(?:,@[\w]+)?\)',l['map'])]
assert len(positions)==len(set(positions))==42
assert all(0<=a<4 and 0<=b<12 for a,b in positions)
assert [list(x) for x in positions]==migration['matrix']['positions']
# Visual geometry is independent of electrical coordinates. Verify every
# source cap top-left, rotation and pivot against the actual RMK render map.
physical=json.loads((root/'source'/'portajohn.json').read_text())['layouts']['default_layout']['layout']
assert [(k['row'],k['col']) for k in physical]==positions
# CAD-derived layout is center-pivoted, not the earlier approximate cluster pivots.
assert all(abs(k['rx']-k['x']-.5)<1e-6 and abs(k['ry']-k['y']-.5)<1e-6 for k in physical)
# Original PortaJohn42 is mirror-symmetric, including the six thumb caps.
axis_x=(physical[0]['rx']+physical[11]['rx'])/2
for a,b in zip(physical[36:39],reversed(physical[39:42])):
    assert abs(a['y']-b['y'])<1e-6 and a['r']==-b['r']
    assert abs((a['rx']+b['rx'])/2-axis_x)<1e-6
# Source-native dimensional reference: negative/positive 96.914, 76.575,
# 56.548 mm from center line, retaining the original 19 mm key pitch.
assert all(abs((axis_x-k['rx'])*19-mm)<.002 for k,mm in zip(physical[36:39],(96.914,76.575,56.548)))
rendered=[]
for row,line in enumerate(l['map'].strip().splitlines()):
    rotation=None
    cursor=0
    for token in line.split():
        mrot=re.fullmatch(r'\[r=([-\d.]+)@\(([-\d.]+),([-\d.]+)\)\]',token)
        if mrot:
            rotation=tuple(map(float,mrot.groups()))
            continue
        p=re.fullmatch(r'\((\d+),(\d+),([LR]),@([\w]+)\)',token)
        assert p and rotation is not None, token
        rr,cc,hand,shape=p.groups()
        rr,cc=int(rr),int(cc)
        assert rr==row and hand==('L' if cc<6 else 'R')
        s=l['shapes'][shape]
        # RMK adds half a unit to form the center and then rotates about
        # the supplied pivot; matching these inputs also matches the outline.
        assert s.keys()=={'x','y'}
        rendered.append((rr,cc,cursor+s['x'],row+s['y'],*rotation))
        cursor+=1
assert len(rendered)==42
for actual,key in zip(rendered,physical):
    expected=tuple(key[k] for k in ('row','col','x','y','r','rx','ry'))
    assert all(abs(a-b)<1e-6 for a,b in zip(actual,expected)), (actual,expected)
assert d['host']['unlock_keys']==[[0,2],[0,10]]
assert k['layer'][0]['keys'].split()[2]=='W' and k['layer'][0]['keys'].split()[10]=='P'
assert not d['host'].get('insecure', False)
assert m['row_pins']==migration['matrix']['rows'] and m['col_pins']==migration['matrix']['cols']
assert k['layers']==len(k['layer'])==12
for layer in k['layer']:
    assert len(layer['keys'].split())==42,layer['name']
# Match ZMK's default layer-tap (tap-preferred), not its hold-preferred mod-tap.
space = 'LT(1,Space,TapPreferred)'
profiles = d['behavior']['morse']['profiles']
assert k['layer'][0]['keys'].split()[40] == space
assert positions[40] == (3,7)
assert profiles['TapPreferred'] == {
    'normal_mode': True, 'enable_flow_tap': False,
    'hold_timeout': '200ms', 'quick_tap_timeout': '0ms',
}
assert profiles['Direct']['hold_on_other_press'] is True
assert all('LT(1,Space,Direct)' not in layer['keys'] for layer in k['layer'])
assert r['num_ble_profiles']==d['ble']['max_connections']==10
# RMK's SetMacro request includes an index plus count varint and the full macro.
# Bound GetMacro's success wrapper too, then account for the 3-byte header and COBS.
macro_bytes=r['macro_space_size']
count_bytes=max(1,(macro_bytes.bit_length()+6)//7)
frame=3+1+count_bytes+macro_bytes
assert r['rynk_buffer_size'] >= frame+frame//254+2, 'Rynk buffer cannot hold a full macro frame'
assert d['host']['rynk_enabled'] and not d['host']['vial_enabled'] and d['host']['write_requires_unlock']
combos=d['behavior']['combo']['combos']
assert len(combos)<=r['max_combos']
assert all('LT(1,Space,Direct)' not in c['actions'] for c in combos)
assert sum(space in c['actions'] for c in combos) == 21
assert next(x for x in migration['layers'] if x['layer']=='default_layer' and x['index']==40)['rmk'] == space
assert all(x['rmk'] != 'LT(1,Space,Direct)' for x in migration['layers'])
for c in combos:
    assert len(c['actions'])<=r['max_combo_keys']
    assert len(set(c['actions']))==len(c['actions'])
assert not any(c['output']=='Bootloader' for c in combos)
assert len(d['behavior']['macro']['macros'])==3
assert len(d['behavior']['morse']['morses'])==2
assert d['storage']['start_addr']==END
assert len(migration['layers'])==504
# Check actual UF2 framing, address, sequence and family (synthetic test, not firmware).
blocks=list(encode(bytes(range(256))+b'hello'))
assert len(blocks)==2 and all(len(b)==512 for b in blocks)
assert struct.unpack_from('<8I',blocks[0])==(0x0A324655,0x9E5D5157,0x2000,START,256,0,2,FAMILY)
assert blocks[1][32:37]==b'hello'
assert struct.unpack_from('<I',blocks[-1],508)[0]==0x0AB16F30
try:
    list(encode(b'x'*(END-START+1)))
except ValueError:
    pass
else:
    raise AssertionError('oversized UF2 accepted')
print(f"PASS: 42 positions, 12 x 42 bindings, {len(combos)} combo entries, 3 macros, 2 dances, 10 requested BLE links; UF2 framing checked")
