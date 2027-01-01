//! Quiet, bounded presentation/recovery for read-only operations.
//! No transport/owner calls here. Caller must prove the exact live identity
//! and that no edit, teardown, mutation or flash is outstanding.
use std::{collections::VecDeque,time::{Duration,Instant}};
const DELAYS:[Duration;2]=[Duration::from_millis(350),Duration::from_millis(1100)];
const LOG_LIMIT:usize=8;
const LINE_LIMIT:usize=512;

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(super)enum RecoveryState{Pending,Exhausted}
pub(super)struct ReadRecovery<K>{
    key:Option<K>, retries_started:usize, due:Option<Instant>, exhausted:bool,
}
impl<K>Default for ReadRecovery<K>{fn default()->Self{Self{key:None,retries_started:0,due:None,exhausted:false}}}
impl<K:PartialEq>ReadRecovery<K>{
    pub(super)fn reset(&mut self){*self=Self::default();}
    pub(super)fn pending(&self)->bool{self.due.is_some()}
    pub(super)fn next_deadline(&self)->Option<Instant>{self.due}
    pub(super)fn exhausted(&self)->bool{self.exhausted}
    pub(super)fn failed(&mut self,key:K,now:Instant)->RecoveryState{
        if self.key.as_ref()!=Some(&key){self.reset();self.key=Some(key);}
        if self.retries_started>=DELAYS.len(){
            self.due=None;self.exhausted=true;RecoveryState::Exhausted
        }else{
            // Repeated/flooded failure notifications cannot postpone a
            // scheduled retry and never create a second pending request.
            if self.due.is_none(){self.due=Some(now+DELAYS[self.retries_started]);}
            RecoveryState::Pending
        }
    }
    pub(super)fn take_due(&mut self,key:&K,now:Instant)->bool{
        if self.key.as_ref()!=Some(key){self.reset();return false}
        if self.due.is_some_and(|t|now>=t){
            self.due=None;self.retries_started+=1;true
        }else{false}
    }
    /// A pending recovery cannot be replayed after another operation or
    /// an identity/fence transition. Give control back to the operator.
    pub(super)fn cancel_pending(&mut self){
        if self.pending(){self.due=None;self.exhausted=true;}
    }
}
#[derive(Default)]pub(super)struct TechnicalNotes{entries:VecDeque<String>}
impl TechnicalNotes{
    pub(super)fn push(&mut self,raw:&str){
        let line=raw.chars().take(LINE_LIMIT).map(|c|if c.is_control(){' '}else{c}).collect::<String>();
        let line=line.trim();if line.is_empty()||self.entries.back().is_some_and(|s|s==line){return}
        if self.entries.len()==LOG_LIMIT{self.entries.pop_front();}
        self.entries.push_back(line.into());
    }
    pub(super)fn clear(&mut self){self.entries.clear();}
    pub(super)fn entries(&self)->impl Iterator<Item=&str>{self.entries.iter().map(String::as_str)}
    pub(super)fn empty(&self)->bool{self.entries.is_empty()}
}
#[derive(Default)]pub(super)struct DiagnosticLimiter{last:Option<Instant>}
impl DiagnosticLimiter{
    pub(super)fn admit(&mut self,now:Instant)->bool{
        if self.last.is_none_or(|t|now.saturating_duration_since(t)>=Duration::from_millis(250)){
            self.last=Some(now);true
        }else{false}
    }
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn two_bounded_delays_without_flood_postponement(){
        let mut r:ReadRecovery<(u64,&str)>=ReadRecovery::default();let t=Instant::now();let k=(1,"exact");
        assert_eq!(r.failed(k,t),RecoveryState::Pending);
        assert_eq!(r.next_deadline(),Some(t+Duration::from_millis(350)));
        assert_eq!(r.failed(k,t+Duration::from_millis(200)),RecoveryState::Pending);
        assert!(!r.take_due(&k,t+Duration::from_millis(349)));
        assert!(r.take_due(&k,t+Duration::from_millis(350)));
        assert!(!r.take_due(&k,t+Duration::from_millis(351)));
        assert_eq!(r.next_deadline(),None);
        assert_eq!(r.failed(k,t+Duration::from_secs(1)),RecoveryState::Pending);
        assert!(r.take_due(&k,t+Duration::from_millis(2100)));
        assert_eq!(r.failed(k,t+Duration::from_secs(3)),RecoveryState::Exhausted);
        assert!(r.exhausted()&&!r.pending());assert!(!r.take_due(&k,t+Duration::from_secs(60)));
    }
    #[test]fn identity_change_or_safety_cancellation_never_replays(){
        let mut r:ReadRecovery<(u64,&str)>=ReadRecovery::default();let t=Instant::now();let old=(1,"old");
        r.failed(old,t);assert!(!r.take_due(&(2,"new"),t+Duration::from_secs(1)));assert!(!r.pending());
        r.failed(old,t);r.cancel_pending();assert!(!r.take_due(&old,t+Duration::from_secs(1)));assert!(r.exhausted());
        r.reset();assert!(!r.pending()&&!r.exhausted());
    }
    #[test]fn diagnostic_log_is_bounded_local_and_limiter_quiet(){
        let mut n=TechnicalNotes::default();for i in 0..20 {n.push(&format!("{i} {}", "x".repeat(800)));}
        assert_eq!(n.entries().count(),8);assert!(n.entries().all(|s|s.chars().count()<=512));
        n.push("one\nline");assert_eq!(n.entries().last(),Some("one line"));n.push("one\nline");assert_eq!(n.entries().count(),8);
        let t=Instant::now();let mut l=DiagnosticLimiter::default();assert!(l.admit(t));assert!(!l.admit(t+Duration::from_millis(249)));assert!(l.admit(t+Duration::from_millis(250)));
        n.clear();assert!(n.empty());
    }
}
