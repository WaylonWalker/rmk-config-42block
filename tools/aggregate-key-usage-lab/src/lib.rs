//! Pure bounded aggregate attribution laboratory. Not wired into RMK or Rynk.
//! No event stream, text, timestamps, key values, storage, or transport.
#![no_std]

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Position {pub row:u8,pub col:u8}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Source {Physical(Position),Synthesized}
/// Verified by a future device-selected adapter. Opaque device identity, exact
/// source/layout signature, not an advertisement name or OS key value.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Identity {pub device_tag:u64,pub layout:[u8;32],pub firmware:[u8;32]}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Window {pub identity:Identity,pub nonce:u64}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Error {Shape,AlreadyEnabled,BaselineNotClear,WrongWindow,ReusedWindow}
/// Internal per-press attribution token, never included in an aggregate
/// receipt. Every replay/held queue entry carries the same token.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Token {device_tag:u64,window_nonce:u64,seq:u64,position:u16}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Begin {Accepted(Token),Duplicate,Ignored,Dropped}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Finalize {Counted,Saturated,AlreadyFinalized,Obsolete,InvalidLayer}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Down {Up,Tracked(Token),Untracked}
#[derive(Clone,Copy,Debug)]
struct Pending {token:Token,released:bool,finalized:bool}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub struct Coverage {
    /// Aggregated enabled duration supplied by caller; no event timestamps.
    pub enabled_ms:u64,
    pub counted_presses:u64,
    /// Overflow attempts are lower-bound counts, never wraparound.
    pub saturated_increments:u64,
    pub dropped_presses:u64,
    pub unresolved_presses:u64,
    pub unmatched_releases:u64,
}
impl Coverage {
    pub fn complete(self,pending_unresolved:usize)->bool{
        self.enabled_ms>0&&self.dropped_presses==0&&self.unresolved_presses==0&&
            self.unmatched_releases==0&&pending_unresolved==0
    }
}
/// Borrowed bounded aggregates only. No token/press order or raw events.
pub struct Snapshot<'a>{
    pub window:Window,pub enabled:bool,pub layers:u8,pub positions:&'a[Position],
    pub counts:&'a[u32],pub coverage:Coverage,pub pending_unresolved:usize,
}
impl Snapshot<'_>{
    pub fn count(&self,layer:u8,position:Position)->Option<u32>{
        if layer>=self.layers{return None}
        let index=self.positions.iter().position(|p|*p==position)?;
        self.counts.get(layer as usize*self.positions.len()+index).copied()
    }
    /// Zero in this bounded window, never lifetime-unused; coverage must be
    /// explicit and complete. Saturation is a lower bound for nonzero cells.
    pub fn not_used_in_window(&self,layer:u8,position:Position)->bool{
        self.coverage.complete(self.pending_unresolved)&&self.count(layer,position)==Some(0)
    }
}

/// POS is populated physical positions, CELLS the reviewed fixed storage
/// budget, PENDING the maximum unfinalized/held attribution receipts. All
/// arrays are compile-time bounded and allocation-free.
pub struct Usage<const POS:usize,const CELLS:usize,const PENDING:usize>{
    positions:[Position;POS],layers:u8,counts:[u32;CELLS],
    window:Option<Window>,enabled:bool,next_seq:u64,
    down:[Down;POS],pending:[Option<Pending>;PENDING],coverage:Coverage,
}
impl<const POS:usize,const CELLS:usize,const PENDING:usize> Usage<POS,CELLS,PENDING>{
    pub fn new(positions:[Position;POS],rows:u8,cols:u8,layers:u8)->Result<Self,Error>{
        if rows==0||cols==0||rows>64||cols>64||layers==0||layers>128||POS==0||
            POS>u16::MAX as usize||PENDING==0||POS.checked_mul(layers as usize).is_none_or(|n|n>CELLS){
            return Err(Error::Shape)
        }
        for (i,p) in positions.iter().enumerate(){
            if p.row>=rows||p.col>=cols||positions[..i].contains(p){return Err(Error::Shape)}
        }
        Ok(Self{positions,layers,counts:[0;CELLS],window:None,enabled:false,next_seq:0,
            down:[Down::Up;POS],pending:[None;PENDING],coverage:Coverage::default()})
    }
    fn start_window(&mut self,window:Window,baseline_clear:bool)->Result<(),Error>{
        if !baseline_clear{return Err(Error::BaselineNotClear)}
        // Nonce monotonic within this instance, prevents old-token replay.
        // A future boot/session adapter supplies an appropriate epoch.
        if window.nonce==0||self.window.is_some_and(|old|window.nonce<=old.nonce){return Err(Error::ReusedWindow)}
        self.window=Some(window);self.enabled=true;self.next_seq=0;
        self.counts.fill(0);self.down.fill(Down::Up);self.pending.fill(None);self.coverage=Coverage::default();
        Ok(())
    }
    pub fn enable(&mut self,window:Window,baseline_clear:bool)->Result<(),Error>{
        if self.enabled{return Err(Error::AlreadyEnabled)}
        self.start_window(window,baseline_clear)
    }
    /// Explicit exact-window destructive reset only. Never resets across a
    /// guessed device/layout, and refuses non-clear physical baseline.
    pub fn reset(&mut self,expected:Window,new_nonce:u64,baseline_clear:bool)->Result<(),Error>{
        if self.window!=Some(expected){return Err(Error::WrongWindow)}
        self.start_window(Window{identity:expected.identity,nonce:new_nonce},baseline_clear)
    }
    pub fn disable(&mut self,expected:Window)->Result<(),Error>{
        if self.window!=Some(expected){return Err(Error::WrongWindow)}
        if self.enabled{
            let unresolved=self.pending.iter().flatten().filter(|p|!p.finalized).count() as u64;
            self.coverage.unresolved_presses=self.coverage.unresolved_presses.saturating_add(unresolved);
            self.pending.fill(None);self.down.fill(Down::Up);self.enabled=false;
        }
        Ok(())
    }
    pub fn advance_coverage(&mut self,elapsed_ms:u64){
        if self.enabled{self.coverage.enabled_ms=self.coverage.enabled_ms.saturating_add(elapsed_ms);}
    }
    /// At actual debounced physical press ingress only, before combo/queue/
    /// sticky/morse resolution. Synthesized sources must use Synthesized.
    pub fn begin_press(&mut self,source:Source)->Begin{
        if !self.enabled{return Begin::Ignored}
        let Source::Physical(pos)=source else{return Begin::Ignored};
        let Some(index)=self.positions.iter().position(|p|*p==pos) else{
            self.coverage.dropped_presses=self.coverage.dropped_presses.saturating_add(1);return Begin::Dropped
        };
        if self.down[index]!=Down::Up{return Begin::Duplicate}
        let Some(slot)=self.pending.iter().position(Option::is_none) else{
            self.down[index]=Down::Untracked;
            self.coverage.dropped_presses=self.coverage.dropped_presses.saturating_add(1);return Begin::Dropped
        };
        let Some(seq)=self.next_seq.checked_add(1) else{
            self.down[index]=Down::Untracked;
            self.coverage.dropped_presses=self.coverage.dropped_presses.saturating_add(1);return Begin::Dropped
        };
        self.next_seq=seq;
        let window=self.window.expect("enabled window");
        let token=Token{device_tag:window.identity.device_tag,window_nonce:window.nonce,seq,position:index as u16};
        self.down[index]=Down::Tracked(token);
        self.pending[slot]=Some(Pending{token,released:false,finalized:false});
        Begin::Accepted(token)
    }
    /// Release closes physical down state, but preserves an unresolved press
    /// token because queued tap/hold/morse/combos may resolve after release.
    pub fn release(&mut self,source:Source){
        if !self.enabled{return}
        let Source::Physical(pos)=source else{return};
        let Some(index)=self.positions.iter().position(|p|*p==pos)else{
            self.coverage.unmatched_releases=self.coverage.unmatched_releases.saturating_add(1);return
        };
        match core::mem::replace(&mut self.down[index],Down::Up){
            Down::Up=>self.coverage.unmatched_releases=self.coverage.unmatched_releases.saturating_add(1),
            Down::Untracked=>{},
            Down::Tracked(token)=>{
                if let Some(slot)=self.pending.iter_mut().find(|p|p.is_some_and(|r|r.token==token)){
                    if slot.is_some_and(|r|r.finalized){*slot=None}
                    else if let Some(r)=slot.as_mut(){r.released=true;}
                }else{self.coverage.unresolved_presses=self.coverage.unresolved_presses.saturating_add(1);}
            }
        }
    }
    /// Requeues are not new presses: adapter can check that a token still
    /// refers to a pending/finalized receipt while retaining it through queue
    /// re-resolution. No counter or coverage change.
    pub fn is_current_token(&self,token:Token)->bool{
        self.enabled&&self.pending.iter().any(|p|p.is_some_and(|r|r.token==token))
    }
    /// Finalize once at the actual resolved physical source layer. For combo
    /// constituents, finalize each original token; never synthesize a press
    /// for the dispatched combo output. Replayed/stale tokens do not count.
    pub fn finalize(&mut self,token:Token,resolved_layer:u8)->Finalize{
        if !self.enabled||self.window.is_none_or(|w|w.identity.device_tag!=token.device_tag||w.nonce!=token.window_nonce){
            return Finalize::Obsolete
        }
        let Some(slot)=self.pending.iter().position(|p|p.is_some_and(|r|r.token==token))else{return Finalize::Obsolete};
        let mut pending=self.pending[slot].expect("selected pending");
        if pending.finalized{return Finalize::AlreadyFinalized}
        pending.finalized=true;
        self.pending[slot]=(!pending.released).then_some(pending);
        if resolved_layer>=self.layers{
            self.coverage.unresolved_presses=self.coverage.unresolved_presses.saturating_add(1);return Finalize::InvalidLayer
        }
        self.coverage.counted_presses=self.coverage.counted_presses.saturating_add(1);
        let count=&mut self.counts[resolved_layer as usize*POS+token.position as usize];
        if *count==u32::MAX{
            self.coverage.saturated_increments=self.coverage.saturated_increments.saturating_add(1);
            Finalize::Saturated
        }else{*count+=1;Finalize::Counted}
    }
    /// Missing source-layer evidence can be marked exactly once; never guess.
    pub fn abandon(&mut self,token:Token)->Finalize{self.finalize(token,self.layers)}
    /// Exact-window read. Only aggregate cells and coverage are exposed.
    pub fn snapshot(&self,expected:Window)->Result<Snapshot<'_>,Error>{
        if self.window!=Some(expected){return Err(Error::WrongWindow)}
        Ok(Snapshot{window:expected,enabled:self.enabled,layers:self.layers,positions:&self.positions,
            counts:&self.counts[..POS*self.layers as usize],coverage:self.coverage,
            pending_unresolved:self.pending.iter().flatten().filter(|p|!p.finalized).count()})
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    type Lab=Usage<4,12,5>;
    const P:[Position;4]=[Position{row:0,col:0},Position{row:0,col:2},Position{row:1,col:0},Position{row:1,col:2}];
    const ID:Identity=Identity{device_tag:1,layout:[1;32],firmware:[2;32]};
    const W:Window=Window{identity:ID,nonce:1};
    fn lab()->Lab{let mut u=Lab::new(P,2,3,3).unwrap();u.enable(W,true).unwrap();u.advance_coverage(1000);u}
    fn begin(u:&mut Lab,i:usize)->Token {let Begin::Accepted(t)=u.begin_press(Source::Physical(P[i]))else{panic!("fresh physical press")};t}
    #[test]fn combo_constituents_count_once_and_synthetic_output_never_counts(){
        let mut u=lab();let a=begin(&mut u,0);let b=begin(&mut u,1);
        assert_eq!(u.begin_press(Source::Synthesized),Begin::Ignored);
        assert_eq!(u.finalize(a,1),Finalize::Counted);assert_eq!(u.finalize(b,0),Finalize::Counted);
        assert_eq!(u.finalize(a,2),Finalize::AlreadyFinalized);
        u.release(Source::Physical(P[0]));u.release(Source::Physical(P[1]));u.release(Source::Synthesized);
        assert_eq!(u.finalize(a,1),Finalize::Obsolete);
        let s=u.snapshot(W).unwrap();assert_eq!(s.coverage.counted_presses,2);
        assert_eq!(s.count(1,P[0]),Some(1));assert_eq!(s.count(0,P[1]),Some(1));assert!(s.not_used_in_window(2,P[0]));
    }
    #[test]fn sticky_and_morse_requeue_resolve_after_release_and_reread(){
        let mut u=lab();let a=begin(&mut u,2);
        // Same token survives requeue/reread; no speculative layer count.
        assert!(u.is_current_token(a));assert!(u.is_current_token(a));
        assert_eq!(u.begin_press(Source::Physical(P[2])),Begin::Duplicate);
        u.release(Source::Physical(P[2]));
        // A second physical press may arrive before the first resolves.
        let b=begin(&mut u,2);assert_ne!(a,b);assert!(u.is_current_token(a));
        assert_eq!(u.snapshot(W).unwrap().pending_unresolved,2);
        assert_eq!(u.finalize(a,2),Finalize::Counted);assert_eq!(u.finalize(a,0),Finalize::Obsolete);
        assert_eq!(u.finalize(b,1),Finalize::Counted);u.release(Source::Physical(P[2]));
        let s=u.snapshot(W).unwrap();assert_eq!(s.count(2,P[2]),Some(1));assert_eq!(s.count(1,P[2]),Some(1));
    }
    #[test]fn saturation_and_missing_attribution_never_claim_complete_zero(){
        let mut u=lab();u.counts[0]=u32::MAX-1;let a=begin(&mut u,0);
        assert_eq!(u.finalize(a,0),Finalize::Counted);u.release(Source::Physical(P[0]));
        let b=begin(&mut u,0);assert_eq!(u.finalize(b,0),Finalize::Saturated);u.release(Source::Physical(P[0]));
        let c=begin(&mut u,1);assert_eq!(u.abandon(c),Finalize::InvalidLayer);u.release(Source::Physical(P[1]));
        let s=u.snapshot(W).unwrap();assert_eq!(s.count(0,P[0]),Some(u32::MAX));assert_eq!(s.coverage.saturated_increments,1);
        assert_eq!(s.coverage.unresolved_presses,1);assert!(!s.not_used_in_window(2,P[3]));
    }
    #[test]fn exact_identity_window_reset_and_disable_fences(){
        let mut u=lab();let a=begin(&mut u,0);
        let wrong=Window{identity:Identity{device_tag:2,..ID},nonce:1};
        assert!(matches!(u.snapshot(wrong),Err(Error::WrongWindow)));
        assert_eq!(u.reset(wrong,2,true),Err(Error::WrongWindow));assert_eq!(u.reset(W,2,false),Err(Error::BaselineNotClear));
        assert_eq!(u.reset(W,1,true),Err(Error::ReusedWindow));
        u.disable(W).unwrap();assert_eq!(u.finalize(a,0),Finalize::Obsolete);
        assert_eq!(u.snapshot(W).unwrap().coverage.unresolved_presses,1);
        u.reset(W,2,true).unwrap();let w2=Window{identity:ID,nonce:2};
        assert_eq!(u.finalize(a,0),Finalize::Obsolete);assert!(u.snapshot(W).is_err());
        assert_eq!(u.snapshot(w2).unwrap().coverage,Coverage::default());
    }
    #[test]fn coincident_sequence_on_other_device_is_not_authority(){
        let mut u=lab();let a=begin(&mut u,0);
        let other=Window{identity:Identity{device_tag:999,..ID},nonce:W.nonce};
        let mut v=Lab::new(P,2,3,3).unwrap();v.enable(other,true).unwrap();
        let b=begin(&mut v,0);assert_ne!(a,b);
        assert_eq!(v.finalize(a,1),Finalize::Obsolete);
        assert_eq!(u.finalize(b,1),Finalize::Obsolete);
        assert_eq!(v.finalize(b,1),Finalize::Counted);
        assert_eq!(u.finalize(a,2),Finalize::Counted);
        assert_eq!(u.snapshot(W).unwrap().count(2,P[0]),Some(1));
        assert_eq!(v.snapshot(other).unwrap().count(1,P[0]),Some(1));
    }
    #[test]fn bounded_pending_overflow_and_shape_rejection(){
        assert!(matches!(Usage::<4,11,2>::new(P,2,3,3),Err(Error::Shape)));
        assert!(matches!(Usage::<4,12,2>::new([P[0];4],2,3,3),Err(Error::Shape)));
        let mut u=Usage::<4,12,1>::new(P,2,3,3).unwrap();
        assert_eq!(u.begin_press(Source::Physical(P[0])),Begin::Ignored);
        assert_eq!(u.enable(W,false),Err(Error::BaselineNotClear));u.enable(W,true).unwrap();u.advance_coverage(100);
        let Begin::Accepted(a)=u.begin_press(Source::Physical(P[0]))else{panic!()};
        assert_eq!(u.begin_press(Source::Physical(P[1])),Begin::Dropped);
        assert_eq!(u.begin_press(Source::Physical(P[1])),Begin::Duplicate);u.release(Source::Physical(P[1]));
        assert_eq!(u.finalize(a,0),Finalize::Counted);u.release(Source::Physical(P[0]));
        let s=u.snapshot(W).unwrap();assert_eq!(s.coverage.dropped_presses,1);assert!(!s.not_used_in_window(1,P[1]));
    }
}

 // QA-only Cortex-M4 ELF symbol sizes; never linked into firmware.
 #[used] #[unsafe(no_mangle)] pub static TMK_USAGE_21_4_16:[u8;core::mem::size_of::<Usage<21,84,16>>()]=[0;core::mem::size_of::<Usage<21,84,16>>()];
 #[used] #[unsafe(no_mangle)] pub static TMK_USAGE_42_8_32:[u8;core::mem::size_of::<Usage<42,336,32>>()]=[0;core::mem::size_of::<Usage<42,336,32>>()];
 #[used] #[unsafe(no_mangle)] pub static TMK_USAGE_78_16_32:[u8;core::mem::size_of::<Usage<78,1248,32>>()]=[0;core::mem::size_of::<Usage<78,1248,32>>()];
 #[used] #[unsafe(no_mangle)] pub static TMK_USAGE_78_32_64:[u8;core::mem::size_of::<Usage<78,2496,64>>()]=[0;core::mem::size_of::<Usage<78,2496,64>>()];
