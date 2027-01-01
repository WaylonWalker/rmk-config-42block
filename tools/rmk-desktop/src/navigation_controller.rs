//! Optional, explicitly focused command-list gamepad input. No keyboard hooks,
//! no device mutations, no persistence of controller IDs, no background poll.
use crate::navigation::{Action,Context,PadButton,Scope,resolve_pad};
use gilrs::{Button,EventType,GamepadId,Gilrs,MappingSource};
use std::time::Duration;

const BUTTONS:[(Button,PadButton);6]=[
    (Button::DPadUp,PadButton::DpadUp),(Button::DPadDown,PadButton::DpadDown),
    (Button::DPadLeft,PadButton::DpadLeft),(Button::DPadRight,PadButton::DpadRight),
    (Button::South,PadButton::South),(Button::East,PadButton::East),
];
fn mapped(b:Button)->Option<PadButton>{BUTTONS.into_iter().find_map(|(button,pad)|(button==b).then_some(pad))}
fn bit(b:PadButton)->u8{match b{PadButton::DpadUp=>1,PadButton::DpadDown=>2,PadButton::DpadLeft=>4,PadButton::DpadRight=>8,PadButton::South=>16,PadButton::East=>32}}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Edge{Press(PadButton),Release(PadButton)}
/// A focus epoch starts disarmed. An intentional press/release cycle is needed
/// before acting, even if the platform reports an initial neutral cached state.
/// No held/repeated button can activate a command in a new focus epoch.
struct Gate<Id>{selected:Option<Id>,held:u8,saw_press:bool,armed:bool}
impl<Id> Default for Gate<Id>{fn default()->Self{Self{selected:None,held:0,saw_press:false,armed:false}}}
impl<Id:Copy+Eq> Gate<Id>{
    fn select(&mut self,id:Id){if self.selected!=Some(id){*self=Self{selected:Some(id),..Default::default()};}}
    fn reset(&mut self){*self=Self::default();}
    fn edge(&mut self,context:Context,id:Id,edge:Edge,swap:bool)->Option<Action>{
        if context.scope()!=Some(Scope::CommandList){self.reset();return None;}
        if self.selected!=Some(id){return None;}
        match edge{
            Edge::Press(b)=>{
                let mask=bit(b);let previous=self.held;self.held|=mask;self.saw_press=true;
                // Only one action per all-buttons-released interval. Ignore
                // repeats and a second simultaneous face button/direction.
                if self.armed&&previous==0{resolve_pad(context,b,swap)}else{None}
            },
            Edge::Release(b)=>{
                self.held&=!bit(b);
                if self.held==0&&self.saw_press{self.armed=true;}
                None
            }
        }
    }
}
#[derive(Default)]
pub struct ControllerSource {source:Option<Gilrs>,gate:Gate<GamepadId>,notice:Option<&'static str>}
impl ControllerSource{
    pub fn suspend(&mut self){
        // Drop the platform object itself, not just routing. No reading or
        // queue retention when inactive, unfocused or in a protected surface.
        self.source=None;self.gate.reset();self.notice=None;
    }
    pub fn notice(&self)->Option<&'static str>{self.notice}
    pub fn poll(&mut self,ctx:&eframe::egui::Context,enabled:bool,context:Context,swap:bool)->Option<Action>{
        if !enabled||context.scope()!=Some(Scope::CommandList){self.suspend();return None;}
        if self.source.is_none(){
            if self.notice==Some("Controller input unavailable on this computer."){return None;}
            match Gilrs::new(){
                Ok(source)=>{self.source=Some(source);},
                Err(_)=>{self.notice=Some("Controller input unavailable on this computer.");return None;}
            }
        }
        // Reactive GUI only polls while this explicit native list is focused
        // and the input backend actually exists.
        ctx.request_repaint_after(Duration::from_millis(33));
        let source=self.source.as_mut()?;
        let mut events=Vec::with_capacity(16);
        let mut topology_changed=false;let mut drained_all=false;
        for _ in 0..64{
            let Some(event)=source.next_event()else{drained_all=true;break;};
            match event.event{
                EventType::Connected|EventType::Disconnected=>topology_changed=true,
                EventType::ButtonPressed(b,_)=>if let Some(b)=mapped(b){events.push((event.id,Edge::Press(b)));},
                EventType::ButtonReleased(b,_)=>if let Some(b)=mapped(b){events.push((event.id,Edge::Release(b)));},
                _=>{}
            }
        }
        // Do not dispatch a partial event batch after a flood. Drop the source
        // so queued stale presses cannot carry into the next focus epoch.
        if !drained_all&&source.next_event().is_some(){self.suspend();self.notice=Some("Controller input reset after an event burst.");return None;}
        let eligible:Vec<_>=source.gamepads().filter(|(_,pad)|pad.is_connected()&&pad.mapping_source()!=MappingSource::None&&BUTTONS.into_iter().all(|(button,_)|pad.button_code(button).is_some())).map(|(id,_)|id).collect();
        if eligible.len()!=1{
            self.gate.reset();self.notice=Some(if eligible.is_empty(){"Connect one mapped controller with D-pad and two face buttons."}else{"More than one controller is connected. Disconnect the other controllers for this preview."});
            return None;
        }
        let id=eligible[0];
        if topology_changed||self.gate.selected!=Some(id){
            self.gate.reset();self.gate.select(id);
            self.notice=Some("Press and release a navigation button to start.");
            return None;
        }
        let mut action=None;
        for (event_id,edge) in events{
            let next=self.gate.edge(context,event_id,edge,swap);if action.is_none(){action=next;}
        }
        self.notice=Some(if self.gate.armed{if swap{"D-pad moves · East opens · South goes back"}else{"D-pad moves · South opens · East goes back"}}else{"Press and release a navigation button to start."});
        action
    }
}
#[cfg(test)]mod tests{
    use super::*;
    fn list()->Context{Context{window_focused:true,list_focused:true,..Default::default()}}
    fn warm(g:&mut Gate<u8>,id:u8){g.select(id);assert_eq!(g.edge(list(),id,Edge::Press(PadButton::South),false),None);assert_eq!(g.edge(list(),id,Edge::Release(PadButton::South),false),None);assert!(g.armed);}
    #[test]fn real_library_labels_map_only_six_supported_buttons(){
        assert_eq!(mapped(Button::South),Some(PadButton::South));assert_eq!(mapped(Button::East),Some(PadButton::East));
        assert_eq!(mapped(Button::DPadDown),Some(PadButton::DpadDown));assert_eq!(mapped(Button::North),None);
        assert_eq!(mapped(Button::LeftTrigger),None);
    }
    #[test]fn first_hold_repeat_and_simultaneous_buttons_never_dispatch(){
        let mut g=Gate::default();g.select(1);
        assert_eq!(g.edge(list(),1,Edge::Press(PadButton::South),false),None);
        assert_eq!(g.edge(list(),1,Edge::Press(PadButton::South),false),None);
        assert_eq!(g.edge(list(),1,Edge::Release(PadButton::South),false),None);
        assert_eq!(g.edge(list(),1,Edge::Press(PadButton::DpadDown),false),Some(Action::Next));
        assert_eq!(g.edge(list(),1,Edge::Press(PadButton::South),false),None);
        g.edge(list(),1,Edge::Release(PadButton::DpadDown),false);g.edge(list(),1,Edge::Release(PadButton::South),false);
        assert_eq!(g.edge(list(),1,Edge::Press(PadButton::South),false),Some(Action::Activate));
    }
    #[test]fn inactive_controller_source_never_constructs_platform_backend(){
        let ctx=eframe::egui::Context::default();let mut source=ControllerSource::default();
        assert_eq!(source.poll(&ctx,false,list(),false),None);assert!(source.source.is_none());
        for protected in [Context::default(),Context{practice:true,..list()},Context{game:true,..list()},Context{diagnostic:true,..list()},Context{capture_active:true,..list()},Context{guarded:true,..list()},Context{text_focused:true,command_search_focused:true,window_focused:true,..Default::default()}]{
            assert_eq!(source.poll(&ctx,true,protected,false),None);
            assert!(source.source.is_none());assert!(source.gate.selected.is_none());assert!(source.notice().is_none());
        }
    }
    #[test]fn identity_switch_and_all_protected_contexts_require_rearm(){
        let mut gate=Gate::default();warm(&mut gate,4);
        assert_eq!(gate.edge(list(),8,Edge::Press(PadButton::South),false),None);
        for ctx in [Context::default(),Context{window_focused:true,..Default::default()},Context{window_focused:true,text_focused:true,command_search_focused:true,..Default::default()},
            Context{practice:true,..list()},Context{game:true,..list()},Context{diagnostic:true,..list()},Context{guarded:true,..list()},Context{capture_active:true,..list()},Context{other_modal:true,..list()}]{
            if !gate.armed{warm(&mut gate,4);}
            assert_eq!(gate.edge(ctx,4,Edge::Press(PadButton::South),false),None);
            assert!(gate.selected.is_none());assert!(!gate.armed);
        }
        warm(&mut gate,4);gate.select(9);
        assert_eq!(gate.edge(list(),9,Edge::Press(PadButton::South),false),None);
        gate.edge(list(),9,Edge::Release(PadButton::South),false);
        assert_eq!(gate.edge(list(),9,Edge::Press(PadButton::South),true),Some(Action::Back));
    }
}
