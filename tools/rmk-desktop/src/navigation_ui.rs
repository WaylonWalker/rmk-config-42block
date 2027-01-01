//! Focused native navigation settings and command picker. No global event hook.
use crate::{bench,navigation::{Action,Chord,Context,Key,Preset,Settings}};
use eframe::egui;
use std::{fs,io::{self,Read,Write},path::{Path,PathBuf}};

fn path()->Option<PathBuf>{
    let env=|key|std::env::var_os(key).map(PathBuf::from).filter(|p|p.is_absolute());
    let root=if cfg!(target_os="windows"){env("APPDATA")}
        else if cfg!(target_os="macos"){env("HOME").map(|p|p.join("Library/Application Support"))}
        else{env("XDG_CONFIG_HOME").or_else(||env("HOME").map(|p|p.join(".config")))};
    Some(root?.join("ticklemykeys").join("navigation-v1.json"))
}
fn load(file:&Path,mac:bool)->Option<Settings>{
    let meta=fs::symlink_metadata(file).ok()?;if !meta.is_file()||meta.len()>65536{return None;}
    let mut text=String::new();fs::File::open(file).ok()?.take(65537).read_to_string(&mut text).ok()?;
    Settings::import(&text,mac).ok()
}
fn save(file:&Path,settings:&Settings,mac:bool)->io::Result<()>{
    settings.validate(mac).map_err(|_|io::ErrorKind::InvalidData)?;
    let parent=file.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(parent)?;
    if let Ok(m)=fs::symlink_metadata(file){if !m.is_file(){return Err(io::ErrorKind::InvalidData.into());}}
    let tmp=file.with_extension(format!("tmp-{}",std::process::id()));
    let mut opts=fs::OpenOptions::new();opts.write(true).create_new(true);
    #[cfg(unix)]{use std::os::unix::fs::OpenOptionsExt;opts.mode(0o600);}
    let mut out=opts.open(&tmp)?;
    let result=(|| {out.write_all(settings.export().as_bytes())?;out.sync_all()?;drop(out);fs::rename(&tmp,file)})();
    if result.is_err(){let _=fs::remove_file(tmp);}result
}
fn from_egui(k:egui::Key,m:egui::Modifiers)->Option<Chord>{
    use egui::Key as E;
    let key=match k{
        E::A=>Key::A,E::B=>Key::B,E::C=>Key::C,E::D=>Key::D,E::E=>Key::E,E::F=>Key::F,E::G=>Key::G,E::H=>Key::H,E::I=>Key::I,E::J=>Key::J,E::K=>Key::K,E::L=>Key::L,E::M=>Key::M,E::N=>Key::N,E::O=>Key::O,E::P=>Key::P,E::Q=>Key::Q,E::R=>Key::R,E::S=>Key::S,E::T=>Key::T,E::U=>Key::U,E::V=>Key::V,E::W=>Key::W,E::X=>Key::X,E::Y=>Key::Y,E::Z=>Key::Z,
        E::Num0=>Key::Num0,E::Num1=>Key::Num1,E::Num2=>Key::Num2,E::Num3=>Key::Num3,E::Num4=>Key::Num4,E::Num5=>Key::Num5,E::Num6=>Key::Num6,E::Num7=>Key::Num7,E::Num8=>Key::Num8,E::Num9=>Key::Num9,
        E::ArrowUp=>Key::Up,E::ArrowDown=>Key::Down,E::ArrowLeft=>Key::Left,E::ArrowRight=>Key::Right,E::PageUp=>Key::PageUp,E::PageDown=>Key::PageDown,E::Enter=>Key::Enter,E::Escape=>Key::Escape,E::Space=>Key::Space,E::Tab=>Key::Tab,E::Backspace=>Key::Backspace,
        E::F1=>Key::F1,E::F2=>Key::F2,E::F3=>Key::F3,E::F4=>Key::F4,E::F5=>Key::F5,E::F6=>Key::F6,E::F7=>Key::F7,E::F8=>Key::F8,E::F9=>Key::F9,E::F10=>Key::F10,E::F11=>Key::F11,E::F12=>Key::F12,
        _=>return None,
    };
    Some(Chord{key,ctrl:m.ctrl,alt:m.alt,shift:m.shift,cmd:m.mac_cmd})
}
/// Resolve only one matching non-repeat event, only after explicit context
/// authorization. Never observe raw input outside the focused app window.
fn consume(ctx:&egui::Context,mut f:impl FnMut(Chord)->Option<Action>)->Option<Action>{
    ctx.input_mut(|input|{
        if !input.focused{return None;}
        let found=input.events.iter().enumerate().find_map(|(i,e)|{
            if let egui::Event::Key{key,pressed:true,repeat:false,modifiers,..}=e{Some((i,f(from_egui(*key,*modifiers)?)?))}else{None}
        });
        if let Some((i,a))=found{input.events.remove(i);Some(a)}else{None}
    })
}
fn capture(ctx:&egui::Context)->Option<Chord>{
    ctx.input_mut(|input|{
        if !input.focused{return None;}
        let found=input.events.iter().enumerate().find_map(|(i,e)|{
            if let egui::Event::Key{key,pressed:true,repeat:false,modifiers,..}=e{Some((i,from_egui(*key,*modifiers)?))}else{None}
        });
        if let Some((i,c))=found{input.events.remove(i);Some(c)}else{None}
    })
}
#[derive(Clone,Copy,PartialEq,Eq)] enum Tab {Commands,Shortcuts}
pub struct NavigationUi {
    pub open:bool, active:Settings,draft:Settings,file:Option<PathBuf>,tab:Tab,query:String,shortcut_query:String,
    selected:usize,focus_search:bool,record:Option<Action>,message:Option<String>,pending:Option<Action>,
    #[cfg(feature="navigation-controller-preview")]controller:crate::navigation_controller::ControllerSource,
}
impl Default for NavigationUi {
    fn default()->Self{Self{open:false,active:Settings::default(),draft:Settings::default(),file:None,tab:Tab::Commands,query:String::new(),shortcut_query:String::new(),selected:0,focus_search:false,record:None,message:None,pending:None,#[cfg(feature="navigation-controller-preview")]controller:Default::default()}}
}
impl NavigationUi{
    fn mac()->bool{cfg!(target_os="macos")}
    pub fn new()->Self{
        let file=path();let active=file.as_deref().and_then(|p|load(p,Self::mac())).unwrap_or_default();
        Self{draft:active.clone(),active,file,..Default::default()}
    }
    pub fn begin(&mut self){self.open=true;self.draft=self.active.clone();self.tab=Tab::Commands;self.query.clear();self.shortcut_query.clear();self.selected=0;self.focus_search=true;self.record=None;self.message=None;self.pending=None;}
    pub fn close(&mut self){self.open=false;self.record=None;self.draft=self.active.clone();#[cfg(feature="navigation-controller-preview")]self.suspend_controller();}
    #[cfg(feature="navigation-controller-preview")]pub fn suspend_controller(&mut self){self.controller.suspend();}
    pub fn clear_pending(&mut self){self.pending=None;}
    /// Pending commands are one-shot across frames. A focus loss or protected
    /// route discards the action; it never replays after the user returns.
    pub fn take_pending(&mut self,guard:Context)->Option<Action>{let action=self.pending.take();if guard.scope()==Some(crate::navigation::Scope::Workbench){action}else{None}}
    pub fn workbench_shortcut(&self,ctx:&egui::Context,guard:Context)->Option<Action>{
        if self.open||guard.scope()!=Some(crate::navigation::Scope::Workbench){return None;}
        // Egui knows if a widget owns keyboard focus. Requiring no focused
        // widget deliberately prioritizes every actual editor and control.
        if ctx.wants_keyboard_input()||ctx.memory(|m|m.focused().is_some())||ctx.input(|i|i.pointer.any_pressed()){return None;}
        consume(ctx,|chord|self.active.resolve(guard,chord,Self::mac()))
    }
    fn select(&mut self,a:Action){self.pending=Some(a);self.close();}
    fn commands(&mut self,ui:&mut egui::Ui,enabled:&[Action]){
        let list_id=egui::Id::new("navigation-command-list-focus");
        let search_id=egui::Id::new("navigation-command-search");
        let (prior_focus,search_focus)=ui.memory(|m|(m.has_focus(list_id),m.has_focus(search_id)));
        // Standard combobox result keys are allowed only on this exact
        // palette search. Letters, caret/editing shortcuts and preset-specific
        // movement keys remain ordinary text while that field owns focus.
        let key_context=Context{window_focused:ui.input(|i|i.focused),list_focused:prior_focus,text_focused:search_focus,command_search_focused:search_focus,..Default::default()};
        let command=if (prior_focus||search_focus)&&!ui.input(|i|i.pointer.any_pressed()){consume(ui.ctx(),|c|self.active.resolve(key_context,c,Self::mac()))}else{None};
        #[cfg(feature="navigation-controller-preview")]
        let command={let allowed=Context{other_modal:ui.input(|i|i.pointer.any_pressed()),..key_context};let controller=self.controller.poll(ui.ctx(),self.active.controller_enabled,allowed,self.active.controller_swap_accept_back);command.or(controller)};
        ui.label("Type to find commands · ↑ / ↓ select · Enter opens");
        let before=self.query.clone();
        let response=ui.add(egui::TextEdit::singleline(&mut self.query).id(search_id).hint_text("Find a command").desired_width(320.));
        if std::mem::take(&mut self.focus_search){response.request_focus();}
        if self.query!=before{self.selected=0;}
        let query=self.query.to_lowercase();
        let choices:Vec<_>=Action::COMMANDS.into_iter().filter(|a|a.label().to_lowercase().contains(&query)).collect();
        self.selected=self.selected.min(choices.len().saturating_sub(1));
        let focus_button=ui.button("Focus command list");
        let label=ui.label("Keyboard command list");
        let focus=ui.interact(label.rect,list_id,egui::Sense::focusable_noninteractive());
        if focus_button.clicked(){focus.request_focus();}
        let focused=focus.has_focus();
        if let Some(a)=command{match a{
            Action::Previous=>self.selected=self.selected.saturating_sub(1),
            Action::Next=>self.selected=(self.selected+1).min(choices.len().saturating_sub(1)),
            Action::Activate=>if let Some(&a)=choices.get(self.selected).filter(|a|enabled.contains(a)){self.select(a);},
            Action::Back=>self.close(),
            Action::PreviousPanel|Action::NextPanel=>self.tab=Tab::Shortcuts,
            _=>{}
        }}
        if focused{ui.label(egui::RichText::new("Navigation focus · Tab moves to the next control").color(bench::accent()));}
        #[cfg(feature="navigation-controller-preview")]if let Some(notice)=self.controller.notice(){ui.label(egui::RichText::new(notice).color(bench::dim()));}
        ui.separator();
        if choices.is_empty(){ui.label("No matching commands.");}
        for (i,a) in choices.into_iter().enumerate(){
            let available=enabled.contains(&a);let current=(focused||response.has_focus())&&self.selected==i;
            ui.horizontal(|ui|{
                let button=egui::Button::new(egui::RichText::new(a.label()).color(if current{bench::accent_ink()}else{bench::ink()}))
                    .fill(if current{bench::accent()}else{bench::raised()}).min_size(egui::vec2(300.,30.));
                if ui.add_enabled(available,button).clicked(){self.select(a);}
                if let Some(chord)=self.active.key(a,Self::mac()){ui.label(egui::RichText::new(chord.to_string()).monospace().color(bench::dim()));}
                if !available{ui.label(egui::RichText::new(a.unavailable_reason()).color(bench::dim()));}
            });
        }
    }
    fn shortcuts(&mut self,ui:&mut egui::Ui){
        ui.label("Choose familiar navigation. Changes stay on this computer, never on your keyboard.");
        egui::ComboBox::from_id_salt("navigation-preset").selected_text(self.draft.preset.label()).show_ui(ui,|ui|{
            for preset in Preset::ALL{ui.selectable_value(&mut self.draft.preset,preset,preset.label());}
        });
        ui.label(egui::RichText::new(self.draft.preset.describe()).color(bench::dim()));
        ui.label("Standard arrows, Enter and Esc still work in the focused list. Tab always moves focus normally.");
        #[cfg(not(feature="navigation-controller-preview"))]ui.label("Controller navigation: planned. D-pad and configurable accept/back; no controller is monitored by this build.");
        #[cfg(feature="navigation-controller-preview")]{
            ui.checkbox(&mut self.draft.controller_enabled,"Controller navigation in focused command list (preview)");
            ui.add_enabled(self.draft.controller_enabled,egui::Checkbox::new(&mut self.draft.controller_swap_accept_back,"Swap South / East (open / back)"));
            ui.label(egui::RichText::new("Only reads one mapped controller while the command list has focus. Release before starting. No background input.").color(bench::dim()));
        }
        ui.horizontal(|ui|{
            ui.add(egui::TextEdit::singleline(&mut self.shortcut_query).hint_text("Find an action").desired_width(280.));
            if ui.button("Reset custom bindings").clicked(){self.draft.overrides.clear();self.record=None;self.message=None;}
        });
        let query=self.shortcut_query.to_lowercase();
        let mut pending_edit=None;let mut recording_button_focused=false;
        // Capture only on the prior deliberately focused recording control, before
        // egui's normal Button/Enter activation can consume the chosen binding.
        let record_id=|a:Action|egui::Id::new(("navigation-record",a as u8));
        if let Some(a)=self.record{
            if ui.memory(|m|m.has_focus(record_id(a)))&&ui.input(|i|i.focused&&!i.pointer.any_pressed()){
                if let Some(chord)=capture(ui.ctx()){
                    self.record=None;
                    if chord!=Chord::plain(Key::Escape){pending_edit=Some((a,Some(chord)));}
                }
            }else{self.record=None;}
        }
        for a in Action::ALL.into_iter().filter(|a|a.label().to_lowercase().contains(&query)){
            ui.push_id(a as u8,|ui|{
                ui.horizontal(|ui|{
                    ui.label(a.label());
                    ui.label(egui::RichText::new(self.draft.key(a,Self::mac()).map_or_else(||"Not assigned".into(),|c|c.to_string())).monospace().color(bench::accent()));
                    let recording=self.record==Some(a);
                    if recording{
                        let label=ui.label("Press a shortcut · Esc cancels");
                        let r=ui.interact(label.rect,record_id(a),egui::Sense::focusable_noninteractive());
                        recording_button_focused|=r.has_focus();
                    }else if ui.button("Record shortcut").clicked(){
                        self.record=Some(a);self.message=None;ui.memory_mut(|m|m.request_focus(record_id(a)));recording_button_focused=true;
                    }
                    if ui.button("Clear").clicked(){pending_edit=Some((a,None));self.record=None;}
                    if ui.button("Reset").clicked(){if let Err(e)=self.draft.reset_action(a,Self::mac()){self.message=Some(e);}else{self.message=None;}self.record=None;}
                });
            });
        }
        if self.record.is_some()&&!recording_button_focused{self.record=None;}
        if let Some((a,c))=pending_edit{match self.draft.set(a,c,Self::mac()){Ok(())=>self.message=Some("Shortcut updated in settings draft.".into()),Err(e)=>self.message=Some(e)}}
        if let Some(message)=&self.message{ui.label(message);}
        let validation=self.draft.validate(Self::mac());
        if let Err(e)=&validation{ui.label(egui::RichText::new(e).color(bench::warning()));}
        ui.separator();
        ui.horizontal(|ui|{
            if ui.add_enabled(validation.is_ok()&&self.draft!=self.active&&self.record.is_none(),egui::Button::new("Save shortcuts")).clicked(){
                match self.file.as_deref().ok_or(io::ErrorKind::NotFound.into()).and_then(|p|save(p,&self.draft,Self::mac())){
                    Ok(())=>{self.active=self.draft.clone();self.message=Some("Shortcuts saved.".into());},
                    Err(_)=>{self.message=Some("Could not save shortcut settings on this computer. No new shortcuts applied.".into());}
                }
            }
            if ui.add_enabled(validation.is_ok(),egui::Button::new("Copy settings JSON")).clicked(){ui.ctx().copy_text(self.draft.export());self.message=Some("Settings JSON copied.".into());}
            if ui.button("Discard unsaved changes").clicked(){self.draft=self.active.clone();self.record=None;self.message=None;}
        });
    }
    pub fn show(&mut self,ctx:&egui::Context,enabled:&[Action]){
        // Escape belongs to this explicit full-screen palette only; during
        // deliberate shortcut recording it instead cancels the capture.
        if self.record.is_none()&&!ctx.input(|i|i.pointer.any_pressed())&&consume(ctx,|c|(c==Chord::plain(Key::Escape)).then_some(Action::Back)).is_some(){self.close();return;}
        egui::CentralPanel::default().frame(egui::Frame::new().fill(bench::case()).inner_margin(egui::Margin::same(20))).show(ctx,|ui|{
            ui.horizontal(|ui|{
                ui.heading("Navigation");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{if ui.button("Close").clicked(){self.close();}});
            });
            ui.horizontal(|ui|{if ui.selectable_label(self.tab==Tab::Commands,"Commands").clicked(){self.tab=Tab::Commands;self.record=None;self.focus_search=true;}if ui.selectable_label(self.tab==Tab::Shortcuts,"Shortcuts").clicked(){self.tab=Tab::Shortcuts;}});
            egui::ScrollArea::vertical().show(ui,|ui|{if self.tab==Tab::Commands{self.commands(ui,enabled);}else{#[cfg(feature="navigation-controller-preview")]self.suspend_controller();self.shortcuts(ui);}});
        });
    }
}
#[cfg(test)]mod tests{
    use super::*;
    #[test] fn event_conversion_keeps_exact_physical_modifiers(){
        let chord=from_egui(egui::Key::P,egui::Modifiers{ctrl:true,command:true,shift:true,..Default::default()}).unwrap();
        assert_eq!(chord,Chord::primary(Key::P,true,false));
        let chord=from_egui(egui::Key::P,egui::Modifiers{mac_cmd:true,command:true,shift:true,..Default::default()}).unwrap();
        assert_eq!(chord,Chord::primary(Key::P,true,true));
    }
    #[test] fn queued_command_discarded_on_focus_loss_or_protected_frame(){
        let mut ui=NavigationUi::default();
        for guard in [Context::default(),Context{window_focused:true,guarded:true,..Default::default()},Context{window_focused:true,practice:true,..Default::default()}]{
            ui.pending=Some(Action::Boards);assert_eq!(ui.take_pending(guard),None);
            assert_eq!(ui.take_pending(Context{window_focused:true,..Default::default()}),None);
        }
        ui.pending=Some(Action::Boards);assert_eq!(ui.take_pending(Context{window_focused:true,..Default::default()}),Some(Action::Boards));
        assert_eq!(ui.take_pending(Context{window_focused:true,..Default::default()}),None);
    }
    #[test] fn settings_file_round_trip_and_invalid_fallback(){
        let root=std::env::temp_dir().join(format!("tmk-nav-test-{}",std::process::id()));
        let _=fs::remove_dir_all(&root);let file=root.join("navigation-v1.json");let mut s=Settings::default();s.preset=Preset::Vim;
        save(&file,&s,false).unwrap();assert_eq!(load(&file,false),Some(s));
        fs::write(&file,b"malformed").unwrap();assert_eq!(load(&file,false),None);
        fs::remove_dir_all(root).unwrap();
    }
}
