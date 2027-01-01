//! Local Workbench navigation only. No board I/O, background input, or firmware action.
use serde::{Serialize,Deserialize};
use std::{collections::BTreeMap,fmt};

#[derive(Clone,Copy,Debug,PartialEq,Eq,PartialOrd,Ord,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub enum Action { OpenCommands, FindKeys, Boards, Practice, Diagnostics, KeyCourse, WiringGuide, WpmHistory, Behaviors, PreviousLayer, NextLayer, FollowLive, PreviousLayout, NextLayout, Previous, Next, PreviousPanel, NextPanel, Activate, Back }
impl Action {
    pub const ALL:[Self;20]=[Self::OpenCommands,Self::FindKeys,Self::Boards,Self::Practice,Self::Diagnostics,Self::KeyCourse,Self::WiringGuide,Self::WpmHistory,Self::Behaviors,Self::PreviousLayer,Self::NextLayer,Self::FollowLive,Self::PreviousLayout,Self::NextLayout,Self::Previous,Self::Next,Self::PreviousPanel,Self::NextPanel,Self::Activate,Self::Back];
    pub const COMMANDS:[Self;13]=[Self::FindKeys,Self::Boards,Self::Practice,Self::Diagnostics,Self::KeyCourse,Self::WiringGuide,Self::WpmHistory,Self::Behaviors,Self::PreviousLayer,Self::NextLayer,Self::FollowLive,Self::PreviousLayout,Self::NextLayout];
    pub const PREVIEW:[Self;5]=[Self::PreviousLayer,Self::NextLayer,Self::FollowLive,Self::PreviousLayout,Self::NextLayout];
    pub fn label(self)->&'static str {match self {Self::OpenCommands=>"Open command palette",Self::FindKeys=>"Find a key or layer",Self::Boards=>"Show boards",Self::Practice=>"Typing practice",Self::Diagnostics=>"Diagnostics",Self::KeyCourse=>"Key course",Self::WiringGuide=>"Assembly / wiring guide",Self::WpmHistory=>"WPM history",Self::Behaviors=>"Keyboard behaviors",Self::PreviousLayer=>"View previous layer",Self::NextLayer=>"View next layer",Self::FollowLive=>"Follow live layer",Self::PreviousLayout=>"View previous keyboard layout",Self::NextLayout=>"View next keyboard layout",Self::Previous=>"Previous command",Self::Next=>"Next command",Self::PreviousPanel=>"Previous panel",Self::NextPanel=>"Next panel",Self::Activate=>"Open selected command",Self::Back=>"Back / close"}}
    pub fn unavailable_reason(self)->&'static str {match self {Self::FindKeys|Self::Practice=>"Connect a keyboard and read its layout first.",Self::WpmHistory=>"Choose a saved board or read a connected keyboard.",Self::Behaviors=>"This connection does not currently allow read-only behavior inspection.",Self::PreviousLayer|Self::NextLayer=>"No layer in that direction in the current verified layout.",Self::FollowLive=>"Already following, or no verified live layer.",Self::PreviousLayout|Self::NextLayout=>"No keyboard layout in that direction.",_=>"Finish the current view or operation first."}}
    pub fn scope(self)->Scope {match self {Self::Previous|Self::Next|Self::PreviousPanel|Self::NextPanel|Self::Activate|Self::Back=>Scope::CommandList,_=>Scope::Workbench}}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)] pub enum Scope {Workbench,CommandList,CommandSearch}
/// Preconditions must be sampled from the current focused window before each dispatch.
/// Any protected context is inert. No API for OS-wide input, device mutation or unlock.
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub struct Context {pub window_focused:bool,pub text_focused:bool,pub capture_active:bool,pub practice:bool,pub game:bool,pub diagnostic:bool,pub guarded:bool,pub other_modal:bool,pub list_focused:bool,pub command_search_focused:bool}
impl Context {
    pub fn scope(self)->Option<Scope>{
        if !self.window_focused||self.capture_active||self.practice||self.game||self.diagnostic||self.guarded||self.other_modal{return None;}
        if self.command_search_focused{return (self.text_focused&&!self.list_focused).then_some(Scope::CommandSearch);}
        if self.text_focused{return None;}
        Some(if self.list_focused{Scope::CommandList}else{Scope::Workbench})
    }
}

#[derive(Clone,Copy,Debug,PartialEq,Eq,PartialOrd,Ord,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub enum Key { A,B,C,D,E,F,G,H,I,J,K,L,M,N,O,P,Q,R,S,T,U,V,W,X,Y,Z, Num0,Num1,Num2,Num3,Num4,Num5,Num6,Num7,Num8,Num9,Up,Down,Left,Right,PageUp,PageDown,Enter,Escape,Space,Tab,Backspace,F1,F2,F3,F4,F5,F6,F7,F8,F9,F10,F11,F12 }
impl Key {
    fn label(self)->String {match self {Self::Up=>"↑".into(),Self::Down=>"↓".into(),Self::Left=>"←".into(),Self::Right=>"→".into(),Self::PageUp=>"Page Up".into(),Self::PageDown=>"Page Down".into(),Self::Escape=>"Esc".into(),Self::Num0=>"0".into(),Self::Num1=>"1".into(),Self::Num2=>"2".into(),Self::Num3=>"3".into(),Self::Num4=>"4".into(),Self::Num5=>"5".into(),Self::Num6=>"6".into(),Self::Num7=>"7".into(),Self::Num8=>"8".into(),Self::Num9=>"9".into(),x=>format!("{x:?}")}}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq,PartialOrd,Ord,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chord {pub key:Key,#[serde(default)]pub ctrl:bool,#[serde(default)]pub alt:bool,#[serde(default)]pub shift:bool,#[serde(default)]pub cmd:bool}
impl Chord {
    pub const fn plain(key:Key)->Self{Self{key,ctrl:false,alt:false,shift:false,cmd:false}}
    pub const fn control(key:Key)->Self{Self{ctrl:true,..Self::plain(key)}}
    pub const fn primary(key:Key,shift:bool,mac:bool)->Self{Self{ctrl:!mac,cmd:mac,shift,..Self::plain(key)}}
    fn has_command_modifier(self)->bool{self.ctrl||self.alt||self.cmd}
}
impl fmt::Display for Chord{fn fmt(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{for (on,name) in [(self.ctrl,"Ctrl"),(self.alt,"Alt"),(self.shift,"Shift"),(self.cmd,"Cmd")]{if on{write!(f,"{name}+")?;}}write!(f,"{}",self.key.label())}}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub enum Preset {#[default] Standard,Vim,Emacs,VsCode,Cad}
impl Preset{
    pub const ALL:[Self;5]=[Self::Standard,Self::Vim,Self::Emacs,Self::VsCode,Self::Cad];
    pub fn label(self)->&'static str{match self{Self::Standard=>"Standard",Self::Vim=>"Vim-inspired",Self::Emacs=>"Emacs-inspired",Self::VsCode=>"VS Code-inspired",Self::Cad=>"CAD / Blender-inspired"}}
    pub fn describe(self)->&'static str{match self{Self::Standard=>"Arrows, Enter and Esc in the focused command list.",Self::Vim=>"J/K move between commands; H/L change palette panels. Text fields remain normal.",Self::Emacs=>"Ctrl+P/N move between commands; Ctrl+B/F change panels. Text fields remain normal.",Self::VsCode=>"Command palette and arrow-based command navigation.",Self::Cad=>"F3 opens the command palette; arrows navigate the focused list."}}
    pub fn default_binding(self,a:Action,mac:bool)->Option<Chord>{
        use Action::*;use Key::*;
        let key=match a{
            OpenCommands=>return Some(if self==Self::Cad{Chord::plain(F3)}else{Chord::primary(P,true,mac)}),
            Previous=>match self{Self::Vim=>K,Self::Emacs=>return Some(Chord::control(P)),_=>Up},
            Next=>match self{Self::Vim=>J,Self::Emacs=>return Some(Chord::control(N)),_=>Down},
            PreviousPanel=>match self{Self::Vim=>H,Self::Emacs=>return Some(Chord::control(B)),_=>Left},
            NextPanel=>match self{Self::Vim=>L,Self::Emacs=>return Some(Chord::control(F)),_=>Right},
            Activate=>Enter,Back=>if self==Self::Emacs{return Some(Chord::control(G))}else{Escape},
            // Main Workbench's existing text search owns Ctrl/Cmd+F. No competing default.
            _=>return None,
        };Some(Chord::plain(key))
    }
}
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {pub schema:u8,pub preset:Preset,pub overrides:BTreeMap<Action,Option<Chord>>,#[serde(default)]pub controller_enabled:bool,#[serde(default)]pub controller_swap_accept_back:bool}
impl Default for Settings{fn default()->Self{Self{schema:1,preset:Preset::Standard,overrides:BTreeMap::new(),controller_enabled:false,controller_swap_accept_back:false}}}
impl Settings{
    pub fn key(&self,a:Action,mac:bool)->Option<Chord>{self.overrides.get(&a).copied().unwrap_or_else(||self.preset.default_binding(a,mac))}
    /// Explicit equivalent standard navigation remains available in the focused list
    /// regardless of the selected preset or remap. Native Tab remains untouched.
    fn fixed(scope:Scope,c:Chord)->Option<Action>{
        if !matches!(scope,Scope::CommandList|Scope::CommandSearch){return None;}
        if c==Chord::plain(Key::Escape){Some(Action::Back)}
        else if c==Chord::plain(Key::Enter){Some(Action::Activate)}
        else if c==Chord::plain(Key::Up){Some(Action::Previous)}
        else if c==Chord::plain(Key::Down){Some(Action::Next)}
        else {None}
    }
    fn permitted(a:Action,c:Chord)->bool{
        if c.key==Key::Tab{return false;}
        if a.scope()==Scope::Workbench{
            // Never bind unmodified typing/navigation keys in ordinary Workbench.
            if !c.has_command_modifier()&&!matches!(c.key,Key::F1|Key::F2|Key::F3|Key::F4|Key::F5|Key::F6|Key::F7|Key::F8|Key::F9|Key::F10|Key::F11|Key::F12){return false;}
            // Existing find, OS/browser/search/text-editing shortcuts remain reserved.
            if c.key==Key::F&&(c.ctrl||c.cmd)&&!c.alt&&!c.shift{return false;}
            if matches!(c.key,Key::Escape|Key::Enter|Key::Space|Key::Backspace){return false;}
            if matches!(c.key,Key::A|Key::C|Key::V|Key::X|Key::Z|Key::Y|Key::Q|Key::W|Key::S|Key::O|Key::N|Key::T|Key::L|Key::R)&& (c.ctrl||c.cmd)&&!c.alt&&!c.shift{return false;}
        }
        Self::fixed(a.scope(),c).is_none_or(|fixed|fixed==a)
    }
    pub fn validate(&self,mac:bool)->Result<(),String>{
        if self.schema!=1{return Err("Unsupported shortcut settings version.".into());}
        let mut used:BTreeMap<(u8,Chord),Action>=BTreeMap::new();
        for a in Action::ALL{
            if let Some(c)=self.key(a,mac){
                if !Self::permitted(a,c){return Err(format!("{c} is reserved or unsafe for {}.",a.label()));}
                let scope=if a.scope()==Scope::Workbench{0}else{1};
                if let Some(other)=used.insert((scope,c),a){return Err(format!("{c} is already assigned to {}.",other.label()));}
            }
        }Ok(())
    }
    pub fn set(&mut self,a:Action,c:Option<Chord>,mac:bool)->Result<(),String>{
        let mut candidate=self.clone();candidate.overrides.insert(a,c);candidate.validate(mac)?;*self=candidate;Ok(())
    }
    pub fn reset_action(&mut self,a:Action,mac:bool)->Result<(),String>{
        let mut candidate=self.clone();candidate.overrides.remove(&a);candidate.validate(mac)?;*self=candidate;Ok(())
    }
    pub fn resolve(&self,context:Context,c:Chord,mac:bool)->Option<Action>{
        let scope=context.scope()?;
        if let Some(a)=Self::fixed(scope,c){return Some(a);}
        if scope==Scope::CommandSearch{return None;}
        // Invalid/untrusted settings fail closed instead of selecting an ambiguous command.
        self.validate(mac).ok()?;
        Action::ALL.into_iter().find(|a|a.scope()==scope&&self.key(*a,mac)==Some(c))
    }
    pub fn export(&self)->String{serde_json::to_string_pretty(self).unwrap_or_default()}
    pub fn import(text:&str,mac:bool)->Result<Self,String>{
        if text.len()>65536{return Err("Shortcut file is too large.".into());}
        let settings:Self=serde_json::from_str(text).map_err(|_|"Invalid shortcut settings.".to_owned())?;
        settings.validate(mac)?;Ok(settings)
    }
}
/// Pure local-visual navigation, never an actual keyboard layer/firmware change.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct PreviewContext{pub layers:usize,pub viewed:Option<usize>,pub live:Option<usize>,pub variants:usize,pub variant:usize,pub explicit:bool}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum PreviewChange{Layer(Option<usize>),Variant(usize)}
impl PreviewContext{
    pub fn change(self,action:Action)->Option<PreviewChange>{
        let current=self.viewed.filter(|x|*x<self.layers);
        let variant=(self.variant<self.variants).then_some(self.variant);
        match action{
            Action::PreviousLayer=>Some(PreviewChange::Layer(Some(current?.checked_sub(1)?))),
            Action::NextLayer=>Some(PreviewChange::Layer(Some(current?.checked_add(1).filter(|x|*x<self.layers)?))),
            Action::FollowLive=>if self.explicit&&self.live.is_some_and(|x|x<self.layers){Some(PreviewChange::Layer(None))}else{None},
            Action::PreviousLayout=>Some(PreviewChange::Variant(variant?.checked_sub(1)?)),
            Action::NextLayout=>Some(PreviewChange::Variant(variant?.checked_add(1).filter(|x|*x<self.variants)?)),
            _=>None
        }
    }
}
/// One registry for the native palette, settings, and an agent/CLI capability
/// reader. This is describing app navigation, not a remote command endpoint.
pub fn schema(mac:bool)->serde_json::Value{
    let actions:Vec<_>=Action::ALL.into_iter().map(|a|{
        let defaults:Vec<_>=Preset::ALL.into_iter().map(|p|serde_json::json!({"preset":p,"binding":p.default_binding(a,mac)})).collect();
        serde_json::json!({"id":a,"label":a.label(),"scope":if a.scope()==Scope::Workbench{"focused_idle_workbench"}else{"focused_command_list"},"default_bindings":defaults,"unavailable_reason":a.unavailable_reason(),"device_mutation":false})
    }).collect();
    serde_json::json!({"schema":"tmk.navigation.v1","actions":actions,"platform_primary":if mac{"cmd"}else{"ctrl"},"native_dispatch_only":true,"controller_transport":if cfg!(feature="navigation-controller-preview"){"gilrs_native_focus_only_preview"}else{"not_implemented"},"controller_hardware_verified":false,"fixed_list_keys":["Up","Down","Enter","Escape"],"palette_search_keys":["Up","Down","Enter","Escape"],"tab_navigation":"native"})
}
/// A future focused platform gamepad adapter can emit only these standardized
/// physical locations. This is not a controller reader and performs no OS I/O.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]pub enum PadButton{DpadUp,DpadDown,DpadLeft,DpadRight,South,East}
pub fn resolve_pad(context:Context,button:PadButton,swap_accept_back:bool)->Option<Action>{
    if context.scope()!=Some(Scope::CommandList){return None;}
    use PadButton::*;
    Some(match button{DpadUp=>Action::Previous,DpadDown=>Action::Next,DpadLeft=>Action::PreviousPanel,DpadRight=>Action::NextPanel,South=>if swap_accept_back{Action::Back}else{Action::Activate},East=>if swap_accept_back{Action::Activate}else{Action::Back}})
}
#[cfg(test)]mod tests{
    use super::*;
    fn idle()->Context{Context{window_focused:true,..Default::default()}}
    #[test]fn all_presets_valid_and_standard_fallback_remains(){for mac in [false,true]{for preset in Preset::ALL{let s=Settings{preset,..Default::default()};assert!(s.validate(mac).is_ok(),"{preset:?}");let list=Context{list_focused:true,..idle()};assert_eq!(s.resolve(list,Chord::plain(Key::Escape),mac),Some(Action::Back));assert_eq!(s.resolve(list,Chord::plain(Key::Up),mac),Some(Action::Previous));assert_eq!(s.resolve(idle(),Chord::plain(Key::J),mac),None);}}}
    #[test]fn all_protected_contexts_inert_even_with_valid_command(){
        let s=Settings::default();let c=Chord::primary(Key::P,true,false);
        for ctx in [Context::default(),Context{text_focused:true,..idle()},Context{capture_active:true,..idle()},Context{practice:true,..idle()},Context{game:true,..idle()},Context{diagnostic:true,..idle()},Context{guarded:true,..idle()},Context{other_modal:true,..idle()}]{assert_eq!(s.resolve(ctx,c,false),None);assert_eq!(resolve_pad(ctx,PadButton::South,false),None);}
    }
    #[test]fn conflicts_fail_closed_and_do_not_change_existing_settings(){
        let mut s=Settings::default();let before=s.clone();assert!(s.set(Action::Next,Some(Chord::plain(Key::Up)),false).is_err());assert_eq!(s,before);
        assert!(s.set(Action::FindKeys,Some(Chord::primary(Key::P,true,false)),false).is_err());assert_eq!(s,before);
        assert!(s.set(Action::Boards,Some(Chord::plain(Key::A)),false).is_err());assert!(s.set(Action::Boards,Some(Chord::control(Key::C)),false).is_err());
        assert!(s.set(Action::Previous,Some(Chord::plain(Key::Tab)),false).is_err());
        assert!(s.set(Action::Boards,Some(Chord::control(Key::B)),false).is_ok());
        assert_eq!(s.resolve(idle(),Chord::control(Key::B),false),Some(Action::Boards));
    }
    #[test]fn scope_priority_exact_modifier_and_round_trip(){
        let mut s=Settings{preset:Preset::Emacs,..Default::default()};assert!(s.set(Action::Boards,Some(Chord::control(Key::B)),false).is_ok());
        let c=Chord::control(Key::B);assert_eq!(s.resolve(idle(),c,false),Some(Action::Boards));
        let list=Context{list_focused:true,..idle()};assert_eq!(s.resolve(list,c,false),Some(Action::PreviousPanel));
        assert_eq!(s.resolve(idle(),Chord{shift:true,..c},false),None);
        assert_eq!(Settings::import(&s.export(),false).unwrap(),s);assert!(Settings::import("{\"schema\":2,\"preset\":\"vim\",\"overrides\":{}}",false).is_err());
        assert!(s.reset_action(Action::Boards,false).is_ok());assert_eq!(s.resolve(idle(),c,false),None);
    }
    #[test]fn explicit_palette_search_only_resolves_standard_result_keys(){
        let s=Settings{preset:Preset::Vim,..Default::default()};
        let ctx=Context{text_focused:true,command_search_focused:true,..idle()};
        assert_eq!(s.resolve(ctx,Chord::plain(Key::Down),false),Some(Action::Next));
        assert_eq!(s.resolve(ctx,Chord::plain(Key::Enter),false),Some(Action::Activate));
        assert_eq!(s.resolve(ctx,Chord::plain(Key::J),false),None);
        assert_eq!(s.resolve(ctx,Chord::plain(Key::Left),false),None);
        assert_eq!(s.resolve(ctx,Chord::primary(Key::P,true,false),false),None);
        assert_eq!(s.resolve(Context{guarded:true,..ctx},Chord::plain(Key::Enter),false),None);
        assert_eq!(s.resolve(Context{practice:true,..ctx},Chord::plain(Key::Enter),false),None);
        assert_eq!(s.resolve(Context{list_focused:true,..ctx},Chord::plain(Key::Enter),false),None);
    }
    #[test]fn visual_preview_routes_are_bounded_and_never_mutate_board(){
        let base=PreviewContext{layers:3,viewed:Some(0),live:Some(0),variants:2,variant:0,explicit:false};
        assert_eq!(base.change(Action::PreviousLayer),None);assert_eq!(base.change(Action::NextLayer),Some(PreviewChange::Layer(Some(1))));
        assert_eq!(base.change(Action::PreviousLayout),None);assert_eq!(base.change(Action::NextLayout),Some(PreviewChange::Variant(1)));
        assert_eq!(base.change(Action::FollowLive),None);
        let end=PreviewContext{viewed:Some(2),variant:1,explicit:true,..base};
        assert_eq!(end.change(Action::NextLayer),None);assert_eq!(end.change(Action::NextLayout),None);
        assert_eq!(end.change(Action::PreviousLayer),Some(PreviewChange::Layer(Some(1))));assert_eq!(end.change(Action::PreviousLayout),Some(PreviewChange::Variant(0)));
        assert_eq!(end.change(Action::FollowLive),Some(PreviewChange::Layer(None)));
        let invalid=PreviewContext{viewed:Some(99),live:None,variant:99,..end};
        for action in Action::PREVIEW{assert_eq!(invalid.change(action),None);}
        let schema=schema(false);assert!(schema["actions"].as_array().unwrap().iter().all(|a|a["device_mutation"]==false));
    }
    #[test]fn controller_contract_swaps_only_accept_and_back(){let list=Context{list_focused:true,..idle()};assert_eq!(resolve_pad(list,PadButton::South,false),Some(Action::Activate));assert_eq!(resolve_pad(list,PadButton::South,true),Some(Action::Back));assert_eq!(resolve_pad(list,PadButton::DpadLeft,true),Some(Action::PreviousPanel));assert_eq!(resolve_pad(idle(),PadButton::South,false),None);}
}
