//! Semantic UI theme resolver. No device IDs, settings, processes or network.
use std::{fs, io::{self, Read, Write}, path::{Path, PathBuf}, time::SystemTime};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Rgb(pub u8, pub u8, pub u8);
impl Rgb {
    pub const fn hex(n: u32) -> Self { Self((n >> 16) as u8, (n >> 8) as u8, n as u8) }
    fn parse(s: &str) -> Option<Self> {
        if s.len() != 7 || !s.starts_with('#') { return None; }
        u32::from_str_radix(&s[1..],16).ok().map(Self::hex)
    }
    pub fn mix(self, other: Self, t: f32) -> Self {
        let c=|a:u8,b:u8| ((a as f32)*(1.-t)+(b as f32)*t).round() as u8;
        Self(c(self.0,other.0),c(self.1,other.1),c(self.2,other.2))
    }
    pub fn luminance(self) -> f64 {
        let c=|v:u8| { let n=f64::from(v)/255.; if n<=0.04045 {n/12.92} else {((n+0.055)/1.055).powf(2.4)} };
        0.2126*c(self.0)+0.7152*c(self.1)+0.0722*c(self.2)
    }
    pub fn contrast(self, other: Self) -> f64 {
        let (a,b)=(self.luminance(),other.luminance()); (a.max(b)+0.05)/(a.min(b)+0.05)
    }
}
const BLACK:Rgb=Rgb(0,0,0);
const WHITE:Rgb=Rgb(255,255,255);
fn legible(original:Rgb, surfaces:&[Rgb], ratio:f64) -> Option<Rgb> {
    let good=|c:Rgb| surfaces.iter().all(|s| c.contrast(*s)>=ratio);
    if good(original) {return Some(original);}
    for n in 1..=100 {
        let t=n as f32/100.;
        for end in [BLACK,WHITE] {
            let c=original.mix(end,t); if good(c) {return Some(c);}
        }
    }
    None
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Preference { FollowSystem, Graphite, Paper, MarkataDark, MarkataLight, Arctic, Plum, Catalog(usize) }
impl Preference {
    pub const ALL:[Self;7]=[Self::FollowSystem,Self::Graphite,Self::Paper,Self::MarkataDark,Self::MarkataLight,Self::Arctic,Self::Plum];
    pub fn key(self)->&'static str {match self {Self::FollowSystem=>"system",Self::Graphite=>"graphite",Self::Paper=>"paper",Self::MarkataDark=>"default-dark",Self::MarkataLight=>"default-light",Self::Arctic=>"arctic",Self::Plum=>"plum",Self::Catalog(i)=>&catalog()[i].id}}
    pub fn label(self)->&'static str {match self {Self::FollowSystem=>"Follow system",Self::Graphite=>"TMK Graphite",Self::Paper=>"TMK Paper",Self::MarkataDark=>"Default Dark",Self::MarkataLight=>"Default Light",Self::Arctic=>"Arctic",Self::Plum=>"Plum",Self::Catalog(i)=>&catalog()[i].label}}
    pub fn all()->impl Iterator<Item=Self>{Self::ALL.into_iter().chain(catalog().iter().enumerate().filter(|(_,e)|!matches!(e.id.as_str(),"default-dark"|"default-light")).map(|(i,_)|Self::Catalog(i)))}
    pub fn from_key(s:&str)->Option<Self>{let s=match s{"markata-dark"=>"default-dark","markata-light"=>"default-light",_=>s};Self::all().find(|p|p.key()==s)}
}
#[derive(serde::Deserialize)]
struct CatalogRoles{canvas:String,surface:String,raised:String,ink:String,muted:String,accent:String,accent_ink:String,accent_fill:String,border:String,error:String,warning:String,success:String}
#[derive(serde::Deserialize)]
struct CatalogEntry{id:String,label:String,dark:bool,roles:CatalogRoles}
#[derive(serde::Deserialize)]
struct CatalogDocument{themes:Vec<CatalogEntry>}
fn catalog()->&'static [CatalogEntry]{
    static CATALOG:std::sync::OnceLock<Vec<CatalogEntry>>=std::sync::OnceLock::new();
    CATALOG.get_or_init(||serde_json::from_str::<CatalogDocument>(include_str!("../../shared-themes/catalog.json")).expect("validated bundled catalog").themes)
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Palette {
    pub dark:bool, pub case:Rgb, pub plate:Rgb, pub raised:Rgb, pub etch:Rgb, pub etch_soft:Rgb,
    pub key:Rgb, pub key_edge:Rgb, pub ink:Rgb, pub dim:Rgb, pub faint:Rgb, pub accent:Rgb,
    pub accent_fill:Rgb, pub accent_ink:Rgb, pub cyan:Rgb, pub error:Rgb, pub warning:Rgb, pub extreme:Rgb,
}
impl Palette {
    fn derive(dark:bool, bg:Rgb, fg:Rgb, accent:Rgb, cyan:Rgb, error:Rgb)->Option<Self>{
        // Derive closely spaced surfaces from the active theme. Reject a mode
        // mismatch or unusable base foreground rather than creating a hybrid.
        if dark != (bg.luminance()<0.30) || fg.contrast(bg)<4.5 {return None;}
        let towards=if dark {WHITE}else{BLACK};
        let plate=bg.mix(towards,if dark{0.035}else{0.025});
        let raised=bg.mix(towards,if dark{0.065}else{0.048});
        let key=bg.mix(towards,if dark{0.09}else{0.07});
        let surfaces=[bg,plate,raised,key];
        let ink=legible(fg,&surfaces,4.5)?;
        let dim=legible(bg.mix(fg,0.68),&surfaces,4.5)?;
        let faint=legible(bg.mix(fg,0.54),&surfaces,4.5)?;
        let accent=legible(accent,&surfaces,4.5)?;
        let cyan=legible(cyan,&surfaces,4.5)?;
        let error=legible(error,&surfaces,4.5)?;
        let warning=legible(Rgb::hex(if dark{0xebbe6f}else{0x8c580c}),&surfaces,4.5)?;
        let accent_fill=bg.mix(accent,0.17);
        let accent_ink=legible(if dark{BLACK}else{WHITE},&[accent],4.5)?;
        // Selection text uses the standard legible ink, not the accent on tint.
        if ink.contrast(accent_fill)<4.5 {return None;}
        let key_edge=legible(bg.mix(fg,0.36),&[key,plate],3.)?;
        Some(Self{dark,case:bg,plate,raised,key,ink,dim,faint,accent,accent_fill,accent_ink,cyan,error,warning,
            etch:key_edge,etch_soft:bg.mix(fg,0.21),key_edge,extreme:bg.mix(if dark{BLACK}else{WHITE},0.18)})
    }
    pub fn bundled(p:Preference, system_dark:bool)->Self {
        if let Preference::Catalog(i)=p{return Self::from_catalog(&catalog()[i]);}
        if matches!(p,Preference::MarkataDark|Preference::MarkataLight){return Self::from_catalog(catalog().iter().find(|e|e.id==p.key()).expect("default themes"));}
        static PRESETS:std::sync::OnceLock<[Palette;6]>=std::sync::OnceLock::new();
        let presets=PRESETS.get_or_init(||[Self::preset(Preference::Graphite),Self::preset(Preference::Paper),
            Self::preset(Preference::MarkataDark),Self::preset(Preference::MarkataLight),
            Self::preset(Preference::Arctic),Self::preset(Preference::Plum)]);
        let i=match p {Preference::FollowSystem=>if system_dark{0}else{1},Preference::Graphite=>0,Preference::Paper=>1,Preference::MarkataDark=>2,Preference::MarkataLight=>3,Preference::Arctic=>4,Preference::Plum=>5,Preference::Catalog(_)=>unreachable!("catalog resolved")};
        presets[i]
    }
    fn from_catalog(entry:&CatalogEntry)->Self{
        let r=&entry.roles;let c=|x:&str|Rgb::parse(x).expect("validated bundled role");
        Self{dark:entry.dark,case:c(&r.canvas),plate:c(&r.surface),raised:c(&r.raised),key:c(&r.raised),
            key_edge:c(&r.border),etch:c(&r.border),etch_soft:c(&r.border),ink:c(&r.ink),dim:c(&r.muted),
            faint:c(&r.muted),accent:c(&r.accent),accent_fill:c(&r.accent_fill),accent_ink:c(&r.accent_ink),
            cyan:c(&r.success),error:c(&r.error),warning:c(&r.warning),extreme:c(&r.canvas)}
    }
    fn preset(p:Preference)->Self{
        let (dark,bg,fg,a,c,e)=match p {
            Preference::FollowSystem|Preference::Catalog(_)=>unreachable!("resolved before preset"),
            Preference::Graphite=>(true,0x141619,0xe8eae6,0xd5f25a,0x65b8c6,0xff977e),
            Preference::Paper=>(false,0xf5f5ef,0x242923,0x557507,0x166b7a,0x9b382a),
            // Markata v0.18 default palettes (MIT): gray/blue values; derived TMK tokens.
            Preference::MarkataDark=>(true,0x111827,0xf3f4f6,0x60a5fa,0x67e8f9,0xf87171),
            Preference::MarkataLight=>(false,0xf9fafb,0x111827,0x1d4ed8,0x0e7490,0xb91c1c),
            Preference::Arctic=>(true,0x26303b,0xe5ebf4,0x8ac6d7,0x95cbb9,0xf0a1a5),
            Preference::Plum=>(true,0x211d2c,0xf1e9f3,0xdab5ee,0xaad8ca,0xffa6b4),
        };
        Self::derive(dark,Rgb::hex(bg),Rgb::hex(fg),Rgb::hex(a),Rgb::hex(c),Rgb::hex(e)).expect("bundled theme contrast")
    }
    /// Flat documented Omarchy 4 format, not a general TOML reader. Accept only
    /// the exact six semantic string fields; ignore unknown color/template data.
    /// Known fields may appear once, in the top-level section only.
    pub fn omarchy(input:&str)->Option<Self>{
        let mut mode=None; let mut bg=None; let mut fg=None; let mut a=None; let mut c=None; let mut e=None;
        let mut section=false;
        for line in input.lines() {
            let line=line.trim();
            if line.is_empty()||line.starts_with('#'){continue;}
            if line.starts_with('['){section=true;continue;}
            if section {continue;}
            let Some((key,value))=line.split_once('=') else {return None;};
            let key=key.trim();
            if !matches!(key,"mode"|"background"|"foreground"|"accent"|"cyan"|"red"){continue;}
            let val=value.trim();
            let quote=val.chars().next()?;
            if quote!='"'&&quote!='\'' {return None;}
            let (s,tail)=val[1..].split_once(quote)?;
            if !tail.trim().is_empty()&&!tail.trim().starts_with('#'){return None;}
            match key {
                "mode"=>{if mode.is_some(){return None;} mode=Some(match s{"dark"=>true,"light"=>false,_=>return None});},
                _=>{let slot=match key {"background"=>&mut bg,"foreground"=>&mut fg,"accent"=>&mut a,"cyan"=>&mut c,"red"=>&mut e,_=>unreachable!()};
                    if slot.is_some(){return None;} *slot=Some(Rgb::parse(s)?);}
            }
        }
        let (dark,bg,fg,a)=(mode?,bg?,fg?,a?);
        let fallback=Self::bundled(Preference::FollowSystem,dark);
        Self::derive(dark,bg,fg,a,c.unwrap_or(fallback.cyan),e.unwrap_or(fallback.error))
    }
}
const MAX_THEME_BYTES:u64=65_536;
fn read_small(path:&Path, max:u64)->io::Result<String>{
    let meta=fs::symlink_metadata(path)?;
    if !meta.is_file()||meta.len()>max{return Err(io::ErrorKind::InvalidData.into());}
    let mut file=fs::File::open(path)?;
    let opened=file.metadata()?;
    #[cfg(unix)] {use std::os::unix::fs::MetadataExt;if meta.ino()!=opened.ino()||meta.dev()!=opened.dev(){return Err(io::ErrorKind::InvalidData.into());}}
    if !opened.is_file()||opened.len()>max{return Err(io::ErrorKind::InvalidData.into());}
    let mut out=String::new();Read::by_ref(&mut file).take(max+1).read_to_string(&mut out)?;
    if out.len() as u64>max{return Err(io::ErrorKind::InvalidData.into());} Ok(out)
}
#[derive(Clone, Copy, Debug, Eq,PartialEq)]
struct Fingerprint { len:u64, modified:Option<SystemTime>, inode:u64, dev:u64 }
fn fingerprint(path:&Path)->Option<Fingerprint>{
    let meta=fs::symlink_metadata(path).ok()?; if !meta.is_file()||meta.len()>MAX_THEME_BYTES{return None;}
    #[cfg(unix)] let (inode,dev)={use std::os::unix::fs::MetadataExt;(meta.ino(),meta.dev())};
    #[cfg(not(unix))] let (inode,dev)=(0,0);
    Some(Fingerprint{len:meta.len(),modified:meta.modified().ok(),inode,dev})
}
/// Exact Omarchy 4 state-file only. No arbitrary user/user-theme source lookup.
pub struct OmarchyTheme { home:PathBuf, fingerprint:Option<Fingerprint>, cached:Option<Palette> }
impl OmarchyTheme {
    pub fn new(home:PathBuf)->Self{Self{home,fingerprint:None,cached:None}}
    pub fn refresh(&mut self)->Option<Palette>{
        let canonical_home=fs::canonicalize(&self.home).ok()?;
        let file=canonical_home.join(".local/state/omarchy/current/theme/colors.toml");
        // Staged by Omarchy into a real directory, no symlinks accepted. Do not
        // follow an external file if a custom theme swaps the path to a symlink.
        let current=if fs::canonicalize(&file).ok().as_ref()==Some(&file){fingerprint(&file)}else{None};
        if current!=self.fingerprint{
            self.fingerprint=current;
            self.cached=current.and_then(|_|read_small(&file,MAX_THEME_BYTES).ok()).and_then(|s|Palette::omarchy(&s));
        }
        self.cached
    }
}
pub fn resolve(pref:Preference, os_dark:bool, omarchy:Option<Palette>)->Palette {
    if pref==Preference::FollowSystem {omarchy.unwrap_or_else(||Palette::bundled(pref,os_dark))}
    else {Palette::bundled(pref,os_dark)}
}
/// Separate TMK-only prefs; no write until the user explicitly chose a theme.
pub fn load_preference(path:&Path)->Preference{
    read_small(path,64).ok().and_then(|s|Preference::from_key(s.trim())).unwrap_or(Preference::FollowSystem)
}
pub fn save_preference(path:&Path,pref:Preference)->io::Result<()>{
    let parent=path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(parent)?;
    if let Ok(m)=fs::symlink_metadata(path){if !m.is_file(){return Err(io::ErrorKind::InvalidData.into());}}
    let temp=path.with_extension(format!("tmp-{}",std::process::id()));
    let mut opts=fs::OpenOptions::new();opts.write(true).create_new(true);
    #[cfg(unix)]{use std::os::unix::fs::OpenOptionsExt;opts.mode(0o600);}
    let mut f=opts.open(&temp)?;
    let result=(|| {writeln!(f,"{}",pref.key())?;f.sync_all()?;drop(f);fs::rename(&temp,path)})();
    if result.is_err(){let _=fs::remove_file(temp);} result
}
#[cfg(test)]
mod tests {
    use super::*;
    fn check(p:Palette){
        for s in [p.case,p.plate,p.raised,p.key] {
            for c in [p.ink,p.dim,p.faint,p.accent,p.cyan,p.error,p.warning] {assert!(c.contrast(s)>=4.5,"{:?} on {:?}: {}",c,s,c.contrast(s));}
        }
        assert!(p.accent_ink.contrast(p.accent)>=4.5);
        assert!(p.ink.contrast(p.accent_fill)>=4.5);
        assert!(p.key_edge.contrast(p.key)>=3.);
    }
    const TOKYO:&str="mode = \"dark\"\naccent = \"#7aa2f7\"\nbackground = \"#1a1b26\"\nforeground = \"#a9b1d6\"\ncyan = \"#449dab\"\nred = \"#f7768e\" # original\n";
    const LATTE:&str="mode = \"light\"\naccent = \"#1e66f5\"\nbackground = \"#eff1f5\"\nforeground = \"#4c4f69\"\ncyan = \"#179299\"\nred = \"#d20f39\"\n";
    #[test] fn bundled_and_actual_omarchy_fixtures_pass_contrast(){
        for p in Preference::all() {check(Palette::bundled(p,true));check(Palette::bundled(p,false));}
        assert_eq!(Preference::all().count(),99);assert_eq!(Preference::from_key("markata-dark"),Preference::from_key("default-dark"));
        check(Palette::omarchy(TOKYO).unwrap());check(Palette::omarchy(LATTE).unwrap());
    }
    #[test] fn malformed_no_hybrid(){
        for bad in ["", "mode = \"light\"", "mode = \"dark\"\nbackground = \"#000000\"\nforeground = \"#010101\"\naccent = \"#bbbbbb\"", "mode = 7"] {assert!(Palette::omarchy(bad).is_none());}
        assert!(Palette::omarchy(&format!("{TOKYO}accent = \"#000000\"")).is_none());
        assert!(Palette::omarchy(&TOKYO.replace("#7aa2f7","#zzzzzz")).is_none());
        assert!(Palette::omarchy(&TOKYO.replace("dark","light")).is_none());
    }
    #[test] fn manual_selection_overrides_system(){
        let o=Palette::omarchy(LATTE).unwrap();
        assert_eq!(resolve(Preference::FollowSystem,true,Some(o)),o);
        assert_eq!(resolve(Preference::Graphite,false,Some(o)),Palette::bundled(Preference::Graphite,false));
        assert!(!resolve(Preference::FollowSystem,false,None).dark);
    }
    #[test] fn atomic_directory_replacement_and_invalid_fallback(){
        let root=std::env::temp_dir().join(format!("tmk-theme-test-{}",std::process::id()));
        let _=fs::remove_dir_all(&root);let state=root.join(".local/state/omarchy/current");
        fs::create_dir_all(state.join("theme")).unwrap();fs::write(state.join("theme/colors.toml"),TOKYO).unwrap();
        let mut watcher=OmarchyTheme::new(root.clone());
        assert!(watcher.refresh().unwrap().dark);
        fs::create_dir(state.join("next-theme")).unwrap();fs::write(state.join("next-theme/colors.toml"),LATTE).unwrap();
        fs::rename(state.join("theme"),state.join("previous")).unwrap();fs::rename(state.join("next-theme"),state.join("theme")).unwrap();
        assert!(!watcher.refresh().unwrap().dark);
        fs::remove_file(state.join("theme/colors.toml")).unwrap();assert!(watcher.refresh().is_none());
        fs::write(state.join("theme/colors.toml"),"broken").unwrap();assert!(watcher.refresh().is_none());
        fs::write(state.join("theme/colors.toml"),vec![b'x';65_537]).unwrap();assert!(watcher.refresh().is_none());
        #[cfg(unix)] {
            fs::remove_file(state.join("theme/colors.toml")).unwrap();
            fs::write(root.join("unrelated"),TOKYO).unwrap();
            std::os::unix::fs::symlink(root.join("unrelated"),state.join("theme/colors.toml")).unwrap();
            assert!(watcher.refresh().is_none());
        }
        let path=root.join("tmk/theme.pref");assert_eq!(load_preference(&path),Preference::FollowSystem);
        save_preference(&path,Preference::Plum).unwrap();assert_eq!(load_preference(&path),Preference::Plum);
        fs::remove_dir_all(root).unwrap();
    }
}
