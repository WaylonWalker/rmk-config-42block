#!/usr/bin/env python3
"""Instrument one detached, exact RMK checkout for HOST UNIT TESTS only.

No runtime build changes: every source hook is cfg(test). No Rynk code,
firmware images, device transport, protocol, persistence or real input.
"""
from pathlib import Path
import subprocess, sys
ROOT=Path(sys.argv[1]).resolve()
SELF=Path(__file__).resolve().parent
PIN="c803cdf737f6f0b3395a7a0021434176a7009082"
def git(*a):
    return subprocess.check_output(["git","-C",str(ROOT),*a],text=True).strip()
assert git("rev-parse","HEAD")==PIN, "wrong upstream source"
assert not git("status","--porcelain"), "dirty checkout"
assert subprocess.run(["git","-C",str(ROOT),"symbolic-ref","-q","HEAD"],capture_output=True).returncode==1, "use detached checkout"
def patch(rel,pairs):
    p=ROOT/rel
    s=p.read_text()
    for a,b in pairs:
        assert s.count(a)==1, (rel,a,s.count(a))
        s=s.replace(a,b)
    p.write_text(s)
base="rmk/src/keyboard"
# Exact pure no_std aggregate engine, stripped of its crate-only attribute
# for embedding as a test module. It never compiles into firmware.
src=(SELF/"src/lib.rs").read_text()
assert src.count("#![no_std]")==1
(ROOT/(base+"/aggregate_lab.rs")).write_text(src.replace("#![no_std]",""))
patch(base+".rs",[
    ("mod caps_word;","#[cfg(test)]\nmod aggregate_lab;\nmod caps_word;"),
    ("pub struct Keyboard<'a> {","pub struct Keyboard<'a> {\n    #[cfg(test)]\n    aggregate_lab: Option<aggregate_lab::Usage<4,12,16>>,"),
    ("        Keyboard {\n            keymap,","        Keyboard {\n            #[cfg(test)]\n            aggregate_lab: None,\n            keymap,"),
    ("            match event.source {\n                KeyboardEventSource::KeyCode(keycode) => {",
     """            // Synthetic host-only test of actual queue ingress.
            #[cfg(test)]
            let usage_token = if let (Some(usage),Some(pos))=(self.aggregate_lab.as_mut(),event.source.as_key_pos()) {
                let source=aggregate_lab::Source::Physical(aggregate_lab::Position{row:pos.row,col:pos.col});
                if event.pressed {
                    match usage.begin_press(source) {aggregate_lab::Begin::Accepted(t)=>Some(t),_=>None}
                } else {usage.release(source);None}
            } else {None};
            match event.source {
                KeyboardEventSource::KeyCode(keycode) => {"""),
    ("                    let mut key = HeldKey::input(event, action, event_time);",
     """                    let mut key = HeldKey::input(event, action, event_time);
                    #[cfg(test)]
                    {
                        key.usage_token=usage_token;
                        // Preserve arrival binding layer for combos, even if
                        // a release resets the per-position layer cache.
                        key.usage_layer=self.keymap.pressed_layer(event.source);
                    }"""),
    ("                key_action = self.keymap.get_action_with_layer_cache(event);",
     """                key_action = self.keymap.get_action_with_layer_cache(event);
                #[cfg(test)]
                {key.usage_layer=self.keymap.pressed_layer(source);}"""),
    ("            let keys = &mut self.held_buffer.keys;\n            if source.is_physical()",
     """            // All early sticky/morse requeue branches completed. Count
            // this exact physical token once at the actual binding layer.
            #[cfg(test)]
            if let (Some(usage),Some(token))=(self.aggregate_lab.as_mut(),key.usage_token){
                usage.finalize(token,key.usage_layer);
            }
            let keys = &mut self.held_buffer.keys;
            if source.is_physical()""")
])
patch(base+"/held_buffer.rs",[
    ("pub struct HeldKey {","""pub struct HeldKey {
    #[cfg(test)]
    pub(super) usage_token: Option<crate::keyboard::aggregate_lab::Token>,
    #[cfg(test)]
    pub(super) usage_layer: u8,"""),
    ("        Self {\n            source,\n            action,\n            state,",
     """        Self {
            #[cfg(test)]
            usage_token:None,
            #[cfg(test)]
            usage_layer:0,
            source,
            action,
            state,""")
])
patch(base+"/combo.rs",[
    ("                    (at, order) = key.seq();",
     """                    (at, order) = key.seq();
                    // Count original constituents, not synthetic combo output.
                    #[cfg(test)]
                    if let (Some(usage),Some(token))=(self.aggregate_lab.as_mut(),key.usage_token){
                        usage.finalize(token,key.usage_layer);
                    }""")
])
with (ROOT/(base+"/test.rs")).open("a") as f:
    f.write("\n"+(SELF/"queue_host_tests.rs").read_text())
print("Applied test-only hooks to exact detached RMK",PIN)
