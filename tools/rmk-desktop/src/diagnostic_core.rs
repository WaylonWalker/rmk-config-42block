//! Pure, read-only observed-position diagnostics. No input, device or filesystem I/O.
use std::collections::{BTreeMap,BTreeSet};

#[derive(Clone,Copy,Debug,PartialEq,Eq,PartialOrd,Ord)]
pub(super) struct Position {pub row:usize,pub col:usize}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub(super) enum Evidence {#[default] Untested, ObservedResponse, ObservedOsResponse, ObservedNoResponse, Skipped}
impl Evidence {
    pub(super) fn text(self)->&'static str {match self {
        Self::Untested=>"Untested", Self::ObservedResponse=>"Observed response",Self::ObservedOsResponse=>"OS response (not device-confirmed)",
        Self::ObservedNoResponse=>"No response observed",Self::Skipped=>"Skipped"}}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(super) struct Trial {pub pos:Position,pub can_observe:bool,pub evidence:Evidence}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(super) enum Finding {
    NoResponses, Row(usize,usize), Column(usize,usize), Isolated(Position),
    MixedOrIncomplete, CompleteObserved, NoEvidence,
}
pub(super) fn analyze(rows:&[Trial])->Vec<Finding> {
    // An unknown, skipped or non-observable position can never count as a failure.
    let missing=|r:&Trial|r.can_observe&&r.evidence==Evidence::ObservedNoResponse;
    let seen=|r:&Trial|matches!(r.evidence,Evidence::ObservedResponse|Evidence::ObservedOsResponse);
    let count_missing=rows.iter().filter(|r|missing(r)).count();
    let count_seen=rows.iter().filter(|r|seen(r)).count();
    if count_missing==0 {
        return vec![if !rows.is_empty()&&count_seen==rows.len(){Finding::CompleteObserved}else{Finding::NoEvidence}];
    }
    if count_seen==0 {return vec![Finding::NoResponses]}
    let mut by_row:BTreeMap<usize,Vec<&Trial>>=BTreeMap::new();
    let mut by_col:BTreeMap<usize,Vec<&Trial>>=BTreeMap::new();
    for r in rows {by_row.entry(r.pos.row).or_default().push(r);by_col.entry(r.pos.col).or_default().push(r);}
    let mut out=Vec::new();let mut covered=BTreeSet::new();
    // A full reported group means all populated positions were actually tested
    // and had an observable expected response. No inference over sparse holes.
    for (n,group) in &by_row {
        if group.len()>=2 && group.iter().all(|r|missing(r)) {
            out.push(Finding::Row(*n,group.len()));covered.extend(group.iter().map(|r|r.pos));
        }
    }
    for (n,group) in &by_col {
        if group.len()>=2 && group.iter().all(|r|missing(r)) {
            out.push(Finding::Column(*n,group.len()));covered.extend(group.iter().map(|r|r.pos));
        }
    }
    for r in rows.iter().filter(|r|missing(r)&&!covered.contains(&r.pos)) {
        // An isolated missing response is only suspected if both shared reported
        // lines include a confirmed observed response. Not a physical diagnosis.
        if by_row.get(&r.pos.row).is_some_and(|g|g.iter().any(|r|seen(r)))&&
            by_col.get(&r.pos.col).is_some_and(|g|g.iter().any(|r|seen(r))) {
            out.push(Finding::Isolated(r.pos));
        } else if !out.contains(&Finding::MixedOrIncomplete) {
            out.push(Finding::MixedOrIncomplete);
        }
    }
    out
}

// Only those ordinary, single HID key actions whose host output could be
// observed are eligible for a "no response observed" trial. Unknown action
// types, modifiers, layer switches, macros and tap/hold are not presumed dead.
pub(super) fn observable_hid(name:&str)->bool {
    (name.len()==1&&name.as_bytes()[0].is_ascii_uppercase())||
    name.strip_prefix("Kc").is_some_and(|n|n.len()==1&&n.as_bytes()[0].is_ascii_digit())||
    matches!(name,"Enter"|"Escape"|"Backspace"|"Tab"|"Space"|"Minus"|"Equal"|"LeftBracket"|"RightBracket"|"Backslash"|"Semicolon"|"Quote"|"Grave"|"Comma"|"Dot"|"Slash"|"Insert"|"Home"|"PageUp"|"Delete"|"End"|"PageDown"|"Right"|"Left"|"Down"|"Up"|"F1"|"F2"|"F3"|"F4"|"F5"|"F6"|"F7"|"F8"|"F9"|"F10"|"F11"|"F12")
}

#[derive(Default,Debug,PartialEq,Eq)]
pub(super) struct FocusPulse {pub armed:bool,pub down:bool,pub up:bool}
impl FocusPulse {
    pub(super) fn arm(&mut self){*self=Self{armed:true,down:false,up:false}}
    pub(super) fn clear(&mut self){*self=Self::default()}
    pub(super) fn observe(&mut self,focused:bool,pressed:bool,released:bool) {
        if !focused {self.clear();return}
        if self.armed {
            // OS events are not device or position proof. Persist only two
            // transient booleans; never key value, text, time or event stream.
            self.down |= pressed;
            if self.down {self.up |= released;}
        }
    }
}

// Future device-confirmed evidence requires a separately reviewed, explicitly
// armed matrix-check operation, exact current owner/session binding, verified
// relock, and one unambiguous matching row/col press+release. This observed-response
// core intentionally has no raw device evidence setter or background capture.
#[cfg(test)]
mod tests {
    use super::*;
    fn t(row:usize,col:usize,e:Evidence)->Trial{Trial{pos:Position{row,col},can_observe:true,evidence:e}}
    #[test] fn sparse_full_row_with_other_response(){
        use Evidence::*;let a=[t(0,0,ObservedNoResponse),t(0,5,ObservedNoResponse),t(2,0,ObservedResponse)];
        assert_eq!(analyze(&a),vec![Finding::Row(0,2)]);
    }
    #[test] fn unknown_or_unobservable_never_full_group(){
        use Evidence::*;let mut a=[t(0,0,ObservedNoResponse),t(0,1,Untested),t(1,1,ObservedResponse)];
        assert!(!analyze(&a).iter().any(|x|matches!(x,Finding::Row(..))));
        a[1].evidence=ObservedNoResponse;a[1].can_observe=false;
        assert!(!analyze(&a).iter().any(|x|matches!(x,Finding::Row(..))));
        a[1].can_observe=true;a[1].evidence=Skipped;
        assert!(!analyze(&a).iter().any(|x|matches!(x,Finding::Row(..))));
    }
    #[test] fn all_missing_not_a_net_diagnosis(){
        use Evidence::*;assert_eq!(analyze(&[t(0,0,ObservedNoResponse),t(0,1,ObservedNoResponse)]),vec![Finding::NoResponses]);
    }
    #[test] fn individual_needs_observed_neighbors_both_axes(){
        use Evidence::*;let a=[t(0,0,ObservedNoResponse),t(0,1,ObservedResponse),t(1,0,ObservedResponse)];
        assert_eq!(analyze(&a),vec![Finding::Isolated(Position{row:0,col:0})]);
        assert_eq!(analyze(&a[..2]),vec![Finding::MixedOrIncomplete]);
    }
    #[test] fn whole_columns_sparse(){
        use Evidence::*;let a=[t(0,2,ObservedNoResponse),t(3,2,ObservedNoResponse),t(3,0,ObservedResponse)];
        assert_eq!(analyze(&a),vec![Finding::Column(2,2)]);
    }
    #[test] fn complete_observed_not_hardware_certified(){
        use Evidence::*;assert_eq!(analyze(&[t(0,0,ObservedResponse)]),vec![Finding::CompleteObserved]);
        assert_eq!(analyze(&[]),vec![Finding::NoEvidence]);
    }
    #[test] fn focus_lost_clears_and_release_alone_not_press(){
        let mut f=FocusPulse::default();f.observe(true,true,true);assert!(!f.down);
        f.arm();f.observe(true,false,true);assert!(!f.up);
        f.observe(true,true,false);assert!(f.down&&!f.up);f.observe(true,false,true);assert!(f.up);
        f.observe(false,true,true);assert_eq!(f,FocusPulse::default());
    }
    #[test] fn ordinary_actions_only(){assert!(observable_hid("A")&&observable_hid("Kc4"));assert!(!observable_hid("No")&&!observable_hid("LeftShift")&&!observable_hid("Unknown"));}
}
