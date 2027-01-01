#!/usr/bin/env python3
"""Reproducible, non-deployable host-simulator lab at exact RMK pin.

Only mutates the explicitly selected scratch checkout, not the firmware build
or user repository. Baseline adds synthetic tests and simulated flash faults.
Experiment adds a conservative Rynk write fence and same-session dirty repair.
"""
from pathlib import Path
import argparse, subprocess

PIN = "c803cdf737f6f0b3395a7a0021434176a7009082"
H = {
    "rmk/src/keymap/macros.rs":"7eaefee004ed1544f978393f5793ae81b6c0bbdb",
    "rmk/src/host/rynk/handlers/macros.rs":"a8ae5d61234a5c5cf98153cecbe4b0503a976848",
    "rmk/src/test_support.rs":"0437412361fad18092b12c237214e66c4d4135b7",
    "rmk/tests/integration/rynk.rs":"f3869b00aad9589d9de4426ddfee6462abeeca0d",
    "rmk/tests/scenarios/rynk_macro.toml":"95f88ca128e201f5b7c1413134d6e1eb06526e63",
}
MACROS = "rmk/src/keymap/macros.rs"
HANDLER = "rmk/src/host/rynk/handlers/macros.rs"
SIM = "rmk/src/test_support.rs"
TEST = "rmk/tests/integration/rynk.rs"
SCENARIO = "rmk/tests/scenarios/rynk_macro.toml"

def read(root,p):return (root/p).read_text()
def write(root,p,s):(root/p).write_text(s)
def replace(s,a,b):
    if s.count(a)!=1: raise ValueError("unexpected pinned source anchor: "+a[:100])
    return s.replace(a,b)
def check_original(root,p):
    actual=subprocess.check_output(["git","-C",str(root),"hash-object",p],text=True).strip()
    if actual!=H[p]:raise ValueError(f"content changed: {p} {actual}")

BASELINE_SCENARIO = '''
# Synthetic pinned-bug observation only, not an accepted behavior.
[[test]]
name = "tmk_macro_lab_baseline_observes_queue_clear"
features = ["storage"]
behavior.macro = { macros = [
  { operations = [
    { operation = "down", keycode = "LCtrl" },
    { operation = "delay", duration = "1000ms" },
    { operation = "up", keycode = "LCtrl" },
  ] },
] }
steps = [
  { tap = { pos = [0, 0], duration = 10 } },
  { rynk = { cmd = "SetMacro", payload = { index = 0, macro_ops = [] } } },
  { delay = 1100 },
]
expect = [["LCtrl"]]
'''
EXPERIMENT_SCENARIO = '''
[[test]]
name = "tmk_macro_lab_guard_preserves_release"
features = ["storage"]
behavior.macro = { macros = [
  { operations = [
    { operation = "down", keycode = "LCtrl" },
    { operation = "delay", duration = "1000ms" },
    { operation = "up", keycode = "LCtrl" },
  ] },
] }
steps = [
  { tap = { pos = [0, 0], duration = 10 } },
  { rynk = { cmd = "SetMacro", payload = { index = 0, macro_ops = [] }, error = "Busy" } },
  { delay = 1100 },
  { rynk = { cmd = "SetMacro", payload = { index = 0, macro_ops = [] } } },
  { rynk = { cmd = "GetMacro", payload = 0, reply = [] } },
]
expect = [["LCtrl"], []]

# Ambiguous pending paused presses latch the fence until a clean reboot.
[[test]]
name = "tmk_macro_lab_paused_guard"
features = ["storage"]
behavior.macro = { macros = [
  { operations = [
    { operation = "down", keycode = "LCtrl" },
    { operation = "pause_for_release" },
    { operation = "up", keycode = "LCtrl" },
  ] },
] }
steps = [
  { press = [0, 0] },
  { delay = 10 },
  { rynk = { cmd = "SetMacro", payload = { index = 0, macro_ops = [] }, error = "Busy" } },
  { release = [0, 0] },
  { delay = 100 },
  { rynk = { cmd = "SetMacro", payload = { index = 0, macro_ops = [] }, error = "Busy" } },
]
expect = [["LCtrl"], []]
'''

PARTIAL_TEST = r'''
/// Synthetic fault after at least one simulated low-level flash write. A later
/// explicit save of a different slot must repair the entire dirty macro buffer.
/// This is NOT proof of atomic persistence across a power cut.
#[cfg(feature = "storage")]
#[test]
fn tmk_macro_lab_partial_save_repair() {
    test_block_on(async {
        let flash = crate::simulator::Flash::new();
        let old_ops = vec![serde_json::json!({"Char":97});48];
        let new_ops = vec![serde_json::json!({"Char":98});48];
        let old_set = serde_json::json!({"index":0,"macro_ops":old_ops}).to_string();
        let new_set = serde_json::json!({"index":0,"macro_ops":new_ops}).to_string();
        let new_reply=serde_json::Value::Array(new_ops).to_string();
        let later_set=r#"{"index":1,"macro_ops":[{"Char":99}]}"#;
        {
            let mut keyboard = SimKeyboard::builder([[[rmk::macros!(0), rmk::macros!(1)]]])
                .build_with_flash(flash.clone()).await;
            keyboard.rynk::<command::SetMacro>(&old_set,RynkReply::Ok("null")).run().await;
            let before=flash.writes();
            flash.fail_writes_after(Some(1));
            keyboard.rynk::<command::SetMacro>(&new_set,RynkReply::Err(RynkError::StorageFault))
                .rynk::<command::GetMacro>("0",RynkReply::Ok(&new_reply)).run().await;
            assert!(flash.writes()>before,"fault must follow a real simulated flash write");
            eprintln!("TMK_LAB_PARTIAL_RAM_CONFIRMED");
            flash.fail_writes_after(None);
            keyboard.rynk::<command::SetMacro>(later_set,RynkReply::Ok("null")).run().await;
            eprintln!("TMK_LAB_EXPLICIT_SECOND_SAVE_ACK");
        }
        let mut keyboard = SimKeyboard::builder([[[rmk::macros!(0),rmk::macros!(1)]]])
            .build_with_flash(flash).await;
        keyboard.rynk::<command::GetMacro>("0",RynkReply::Ok(&new_reply))
            .rynk::<command::GetMacro>("1",RynkReply::Ok(r#"[{"Char":99}]"#)).run().await;
    });
}
'''

FENCE = r'''
/// Experimental conservative fence. Not a replacement for source-specific
/// release ownership. Refuse edits while ordinary held keys remain or any
/// ownership/paused trigger becomes ambiguous. A latch clears only at reboot.
#[cfg(feature = "rynk")]
struct MacroWriteFence {
    held: heapless::Vec<rmk_types::keycode::HidKeyCode,16>,
    uncertain: bool,
}
#[cfg(feature = "rynk")]
impl MacroWriteFence {
    fn new()->Self{Self{held:heapless::Vec::new(),uncertain:false}}
    fn key(action:rmk_types::action::Action)->Option<rmk_types::keycode::HidKeyCode>{
        use rmk_types::{action::Action,keycode::{KeyCode,HidKeyCode}};
        match action{
            Action::Key(KeyCode::Hid(h)) if (HidKeyCode::A<=h&&h<=HidKeyCode::F24&&h!=HidKeyCode::KbPower)||h.is_modifier()=>Some(h),
            _=>None,
        }
    }
    fn observe(&mut self,op:MacroOp){
        match op {
            MacroOp::Press(a)=>match Self::key(a){
                Some(h) if !self.held.contains(&h)=>if self.held.push(h).is_err(){self.uncertain=true},
                _=>self.uncertain=true,
            },
            MacroOp::Release(a)=>match Self::key(a).and_then(|h|self.held.iter().position(|k|*k==h)){
                Some(i)=>{self.held.swap_remove(i);},
                None=>self.uncertain=true,
            },
            MacroOp::Tap(a) if !self.held.is_empty()=>{
                if Self::key(a).is_none_or(|h|self.held.contains(&h)){self.uncertain=true}
            }
            MacroOp::Char(_) if !self.held.is_empty()=>self.uncertain=true,
            MacroOp::PauseForRelease=>self.uncertain=true,
            _=>{},
        }
    }
    fn idle(&self)->bool{self.held.is_empty()&&!self.uncertain}
}
#[cfg(all(test,feature="rynk"))]
mod tmk_macro_lab_fence_tests{
    use super::*;
    use rmk_types::{action::Action,keycode::{HidKeyCode,KeyCode}};
    fn key(h:HidKeyCode)->Action{Action::Key(KeyCode::Hid(h))}
    #[test]
    fn tmk_macro_lab_fence_balanced_and_ambiguous(){
        let mut f=MacroWriteFence::new();let ctrl=key(HidKeyCode::LCtrl);
        assert!(f.idle());f.observe(MacroOp::Press(ctrl));assert!(!f.idle());
        f.observe(MacroOp::Tap(key(HidKeyCode::A)));f.observe(MacroOp::Release(ctrl));assert!(f.idle());
        f.observe(MacroOp::Release(ctrl));assert!(!f.idle());
        let mut f=MacroWriteFence::new();
        f.observe(MacroOp::Press(ctrl));f.observe(MacroOp::Press(ctrl));f.observe(MacroOp::Release(ctrl));assert!(!f.idle());
        let mut f=MacroWriteFence::new();f.observe(MacroOp::PauseForRelease);assert!(!f.idle());
        let mut f=MacroWriteFence::new();
        let keys=[HidKeyCode::A,HidKeyCode::B,HidKeyCode::C,HidKeyCode::D,HidKeyCode::E,HidKeyCode::F,HidKeyCode::G,HidKeyCode::H,
            HidKeyCode::I,HidKeyCode::J,HidKeyCode::K,HidKeyCode::L,HidKeyCode::M,HidKeyCode::N,HidKeyCode::O,HidKeyCode::P,HidKeyCode::Q];
        for h in keys{f.observe(MacroOp::Press(key(h)));}
        for h in keys{f.observe(MacroOp::Release(key(h)));}
        assert!(!f.idle(),"overflow must latch ambiguity rather than silently lose a tracked press");
        let mut f=MacroWriteFence::new();f.observe(MacroOp::Press(ctrl));f.observe(MacroOp::Tap(ctrl));f.observe(MacroOp::Release(ctrl));assert!(!f.idle());
    }
}
'''

def baseline(root):
    for p in H:check_original(root,p)
    s=read(root,SIM)
    s=replace(s,"    fail_writes: std::rc::Rc<core::cell::Cell<bool>>,","    fail_writes: std::rc::Rc<core::cell::Cell<bool>>,\n    fail_after: std::rc::Rc<core::cell::Cell<Option<usize>>>,")
    s=replace(s,"            fail_writes: std::rc::Rc::new(core::cell::Cell::new(false)),","            fail_writes: std::rc::Rc::new(core::cell::Cell::new(false)),\n            fail_after: std::rc::Rc::new(core::cell::Cell::new(None)),")
    s=replace(s,"    pub fn fail_writes(&self, fail: bool) {\n        self.fail_writes.set(fail);\n    }","    pub fn fail_writes(&self, fail: bool) {\n        self.fail_writes.set(fail);\n    }\n\n    /// Synthetic fault after N additional successful low-level writes.\n    pub fn fail_writes_after(&self, additional: Option<usize>) {\n        self.fail_after.set(additional.map(|n|self.writes.get().saturating_add(n)));\n    }")
    s=replace(s,"        if self.fail_writes.get() {","        if self.fail_writes.get()||self.fail_after.get().is_some_and(|n|self.writes.get()>=n) {")
    write(root,SIM,s)
    write(root,TEST,read(root,TEST)+PARTIAL_TEST)
    write(root,SCENARIO,read(root,SCENARIO)+BASELINE_SCENARIO)

def experiment(root):
    check_original(root,MACROS);check_original(root,HANDLER)
    s=read(root,MACROS)
    s=replace(s,"/// The macros: the compiled-in defaults, the buffer a host edits, and the",FENCE+"\n/// The macros: the compiled-in defaults, the buffer a host edits, and the")
    s=replace(s,"    stored: bool,\n    queue: Deque<Cursor, 4>,","    stored: bool,\n    #[cfg(all(feature = \"host\", feature = \"storage\"))]\n    unsaved: bool,\n    #[cfg(feature = \"rynk\")]\n    write_fence: MacroWriteFence,\n    queue: Deque<Cursor, 4>,")
    s=replace(s,"            stored,\n            queue: Deque::new(),","            stored,\n            #[cfg(all(feature = \"host\", feature = \"storage\"))]\n            unsaved: false,\n            #[cfg(feature = \"rynk\")]\n            write_fence: MacroWriteFence::new(),\n            queue: Deque::new(),")
    s=replace(s,"        let mut half = whole;","        // A paused trigger has ambiguous release ownership in this pin.\n        #[cfg(feature = \"rynk\")]\n        if pressed && pause.is_some(){self.write_fence.uncertain=true;}\n        let mut half = whole;")
    s=replace(s,"            if let Some(op) = self.queue.front_mut()?.next(self.buf) {\n                return Some(op);","            if let Some(op) = self.queue.front_mut()?.next(self.buf) {\n                #[cfg(feature = \"rynk\")]\n                self.write_fence.observe(op);\n                return Some(op);")
    s=replace(s,"    #[cfg(feature = \"rynk\")]\n    pub(crate) fn set_slot","    #[cfg(feature = \"rynk\")]\n    pub(crate) fn rynk_replace_idle(&self)->bool{self.queue.is_empty()&&self.write_fence.idle()}\n\n    #[cfg(feature = \"rynk\")]\n    pub(crate) fn set_slot")
    s=replace(s,"    let stored = keymap.macros(|m| m.stored);","    let (stored, unsaved) = keymap.macros(|m| (m.stored,m.unsaved));\n    // Latch before awaiting any flash write: failure or cancellation means\n    // the next explicit save must write every chunk, not just the latest splice.\n    keymap.macros(|m|m.unsaved=true);")
    s=replace(s,"    let chunks = if stored {","    let chunks = if stored && !unsaved {")
    s=replace(s,"        if !stored && idx > 0 && bytes == [0; MACRO_CHUNK_SIZE] {","        if !stored && !unsaved && idx > 0 && bytes == [0; MACRO_CHUNK_SIZE] {")
    s=replace(s,"    keymap.macros(|m| m.stored = true);","    keymap.macros(|m|{m.stored=true;m.unsaved=false;});")
    write(root,MACROS,s)
    s=read(root,HANDLER)
    s=replace(s,"                .macros(|m| m.set_slot(r.index, r.macro_ops.as_bytes()))\n                .ok_or(RynkError::Invalid)?;","                .macros(|m| {\n                    if !m.rynk_replace_idle(){return Err(RynkError::Busy)}\n                    m.set_slot(r.index,r.macro_ops.as_bytes()).ok_or(RynkError::Invalid)\n                })?;")
    write(root,HANDLER,s)
    s=read(root,SCENARIO)
    s=replace(s,BASELINE_SCENARIO,EXPERIMENT_SCENARIO)
    write(root,SCENARIO,s)

def main():
    p=argparse.ArgumentParser()
    p.add_argument("checkout",type=Path)
    p.add_argument("phase",choices=["baseline","experiment"])
    args=p.parse_args();root=args.checkout.resolve()
    head=subprocess.check_output(["git","-C",str(root),"rev-parse","HEAD"],text=True).strip()
    if head!=PIN:raise SystemExit("wrong upstream HEAD")
    if not (root/"rmk/Cargo.toml").is_file():raise SystemExit("wrong checkout")
    if args.phase=="baseline":
        dirty=subprocess.check_output(["git","-C",str(root),"status","--porcelain"],text=True)
        if dirty:raise SystemExit("baseline requires a pristine disposable checkout")
        baseline(root)
    else:experiment(root)
    print("Prepared",args.phase,"at",PIN,"(synthetic host test only)")
if __name__=="__main__":main()
