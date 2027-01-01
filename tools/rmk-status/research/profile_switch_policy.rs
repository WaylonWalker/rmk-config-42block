//! Source-only policy prototype: NO wire dispatch, owner claim or firmware mutation.
//! Pinned RMK c803cdf737f6f0b3395a7a0021434176a7009082, SwitchBleProfile(0x0704).
//! The real owner must supply these values from the same verified session;
//! this module does not authenticate a socket or trust caller-supplied evidence.
//! USB control transport only for initial controlled implementation. BLE
//! may lose the reply when switching itself, and requires separately qualified policy.

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Identity {
    pub profile_id: String,
    pub product: String,
    pub protocol_serial: String,
    pub session_generation: u64,
    // Owner-private nonce bound to peer and lease; never a hardware unit ID.
    pub owner_session: u128,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ControlTransport { Usb, Ble }
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Evidence {
    pub identity: Identity,
    pub verified_owner: bool,
    pub control: ControlTransport,
    pub ble_enabled: bool,
    pub num_ble_profiles: u8,
    pub dongle_profile: Option<u8>,
    pub connection_status_count: usize,
    pub selected: u8,
    pub monotonic_ms: u64,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Hold {
    Unauthorized, WrongIdentity, InvalidEvidence, Stale, UnqualifiedTransport,
    Unsupported, InvalidHostSlot, AlreadySelected, ChangedPreview,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Preview {
    evidence: Evidence,
    requested_slot: u8,
}
const FRESH_MS: u64 = 2_000;
fn evidence_check(e: &Evidence, target: &Identity, now: u64, slot: u8) -> Result<(), Hold> {
    if !e.verified_owner || &e.identity != target || target.profile_id.is_empty()
        || target.product.is_empty() || target.protocol_serial.is_empty()
        || target.session_generation == 0 || target.owner_session == 0 {
        return Err(Hold::WrongIdentity);
    }
    if now.checked_sub(e.monotonic_ms).is_none_or(|age| age > FRESH_MS) { return Err(Hold::Stale); }
    if e.control != ControlTransport::Usb { return Err(Hold::UnqualifiedTransport); }
    if !e.ble_enabled || e.num_ble_profiles == 0 { return Err(Hold::Unsupported); }
    // Protocol host profiles are 0..num_ble_profiles with the optional dongle appended.
    // Reject ambiguity instead of offering unqualified dongle switching.
    if e.dongle_profile.is_some_and(|d| d != e.num_ble_profiles)
        || e.connection_status_count != usize::from(e.num_ble_profiles) + usize::from(e.dongle_profile.is_some())
        || usize::from(e.selected) >= e.connection_status_count {
        return Err(Hold::InvalidEvidence);
    }
    if slot >= e.num_ble_profiles { return Err(Hold::InvalidHostSlot); }
    Ok(())
}
pub fn preview(e: &Evidence, target: &Identity, slot: u8, now: u64) -> Result<Preview, Hold> {
    evidence_check(e, target, now, slot)?;
    if slot == e.selected { return Err(Hold::AlreadySelected); }
    Ok(Preview{evidence:e.clone(),requested_slot:slot})
}

/// Caller must bind authorization to the displayed preview. Consumes the
/// preview; real owner must also make the token single-use in its own ledger.
/// Returning the slot is not authority to write: there is no wire call here.
pub fn admit(p: Preview, fresh: &Evidence, explicit_authorized: bool, now: u64) -> Result<ReceiptTracker, Hold> {
    if !explicit_authorized { return Err(Hold::Unauthorized); }
    evidence_check(fresh, &p.evidence.identity, now, p.requested_slot)?;
    if now.checked_sub(p.evidence.monotonic_ms).is_none_or(|age| age > FRESH_MS) {
        return Err(Hold::Stale);
    }
    let mut expected=p.evidence.clone();
    expected.monotonic_ms=fresh.monotonic_ms;
    if expected != *fresh || fresh.monotonic_ms < p.evidence.monotonic_ms { return Err(Hold::ChangedPreview); }
    Ok(ReceiptTracker{identity:fresh.identity.clone(),requested_slot:p.requested_slot,
        sent_ms:now, state:State::Pending})
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WireReply { Accepted, NotReady, Invalid, Error, Lost }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum State { Pending, Accepted(u64), Terminal }
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Outcome {
    AwaitingObservation{ack_latency_ms:u64},
    Observed{ack_latency_ms:u64, observation_latency_ms:u64},
    Rejected,
    Unknown,
}
pub struct ReceiptTracker {
    identity: Identity,
    requested_slot: u8,
    sent_ms: u64,
    state: State,
}
impl ReceiptTracker {
    pub fn requested_slot(&self) -> u8 { self.requested_slot }
    pub fn wire_reply(&mut self, reply: WireReply, now: u64) -> Outcome {
        let State::Pending = self.state else { self.state=State::Terminal; return Outcome::Unknown; };
        let Some(elapsed) = now.checked_sub(self.sent_ms) else { self.state=State::Terminal; return Outcome::Unknown; };
        match reply {
            WireReply::Accepted => { self.state=State::Accepted(now); Outcome::AwaitingObservation{ack_latency_ms:elapsed} }
            WireReply::NotReady | WireReply::Invalid => { self.state=State::Terminal; Outcome::Rejected }
            WireReply::Error | WireReply::Lost => { self.state=State::Terminal; Outcome::Unknown }
        }
    }
    /// Only an acknowledged command followed by exact same-session fresh
    /// ConnectionChange/readback can be observed. Pre-ack or late/mismatched
    /// events cannot prove that this command selected the requested slot.
    pub fn observe(&mut self, same: &Evidence, now: u64) -> Outcome {
        let State::Accepted(ack)=self.state else { self.state=State::Terminal; return Outcome::Unknown; };
        if evidence_check(same,&self.identity,now,self.requested_slot).is_err()
            || same.monotonic_ms < ack || now.checked_sub(self.sent_ms).is_none_or(|elapsed| elapsed > FRESH_MS) {
            self.state=State::Terminal; return Outcome::Unknown;
        }
        if same.selected != self.requested_slot { return Outcome::AwaitingObservation{ack_latency_ms:ack-self.sent_ms}; }
        self.state=State::Terminal;
        Outcome::Observed{ack_latency_ms:ack-self.sent_ms, observation_latency_ms:same.monotonic_ms-self.sent_ms}
    }
    /// Disconnect or timeout is always unknown, never an implicit retry.
    pub fn timeout(&mut self) -> Outcome { self.state=State::Terminal; Outcome::Unknown }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn evidence() -> Evidence { Evidence{
        identity:Identity{profile_id:"board-0123456789ab".into(),product:"tmk-sam".into(),protocol_serial:"rynk:123456".into(),session_generation:3,owner_session:42},
        verified_owner:true,control:ControlTransport::Usb,ble_enabled:true,num_ble_profiles:10,
        dongle_profile:None,connection_status_count:10,selected:0,monotonic_ms:1000,
    }}
    fn tracker() -> ReceiptTracker {
        let e=evidence(); admit(preview(&e,&e.identity,9,1100).unwrap(),&e,true,1200).unwrap()
    }
    #[test] fn exact_host_slots_and_noop() {
        let mut e=evidence();
        assert_eq!(preview(&e,&e.identity,0,1100),Err(Hold::AlreadySelected));
        assert_eq!(preview(&e,&e.identity,10,1100),Err(Hold::InvalidHostSlot));
        e.dongle_profile=Some(10);e.connection_status_count=11;
        assert_eq!(preview(&e,&e.identity,10,1100),Err(Hold::InvalidHostSlot));
        assert!(preview(&e,&e.identity,9,1100).is_ok());
    }
    #[test] fn unsupported_and_unqualified() {
        let mut e=evidence();e.ble_enabled=false;
        assert_eq!(preview(&e,&e.identity,1,1100),Err(Hold::Unsupported));
        e.ble_enabled=true;e.control=ControlTransport::Ble;
        assert_eq!(preview(&e,&e.identity,1,1100),Err(Hold::UnqualifiedTransport));
        e.control=ControlTransport::Usb;e.connection_status_count=9;
        assert_eq!(preview(&e,&e.identity,1,1100),Err(Hold::InvalidEvidence));
    }
    #[test] fn exact_session_and_authorization() {
        let e=evidence();let p=preview(&e,&e.identity,1,1100).unwrap();
        assert!(matches!(admit(p,&e,false,1200),Err(Hold::Unauthorized)));
        let p=preview(&e,&e.identity,1,1100).unwrap();let mut f=e.clone();f.identity.owner_session=43;
        assert!(matches!(admit(p,&f,true,1200),Err(Hold::WrongIdentity)));
        let p=preview(&e,&e.identity,1,1100).unwrap();f=e.clone();f.selected=2;
        assert!(matches!(admit(p,&f,true,1200),Err(Hold::ChangedPreview)));
    }
    #[test] fn stale_and_reversed_time_hold() {
        let e=evidence();
        assert_eq!(preview(&e,&e.identity,1,3001),Err(Hold::Stale));
        assert_eq!(preview(&e,&e.identity,1,999),Err(Hold::Stale));
        let p=preview(&e,&e.identity,1,1100).unwrap();
        assert!(matches!(admit(p,&e,true,4000),Err(Hold::Stale)));
    }
    #[test] fn accepted_is_not_observed() {
        let mut tracker=tracker();assert_eq!(tracker.requested_slot(),9);
        assert_eq!(tracker.wire_reply(WireReply::Accepted,1210),Outcome::AwaitingObservation{ack_latency_ms:10});
        let mut e=evidence();e.monotonic_ms=1220;
        assert_eq!(tracker.observe(&e,1230),Outcome::AwaitingObservation{ack_latency_ms:10});
        e.selected=9;e.monotonic_ms=1250;
        assert_eq!(tracker.observe(&e,1260),Outcome::Observed{ack_latency_ms:10,observation_latency_ms:50});
        assert_eq!(tracker.observe(&e,1270),Outcome::Unknown);
    }
    #[test] fn lost_and_rejected_do_not_retry() {
        for (reply,out) in [(WireReply::Lost,Outcome::Unknown),(WireReply::NotReady,Outcome::Rejected),(WireReply::Error,Outcome::Unknown)] {
            let mut tracker=tracker();assert_eq!(tracker.wire_reply(reply,1210),out);
            let mut e=evidence();e.selected=9;e.monotonic_ms=1220;
            assert_eq!(tracker.observe(&e,1230),Outcome::Unknown);
        }
    }
    #[test] fn wrong_generation_or_old_push_is_unknown() {
        let mut t=tracker();t.wire_reply(WireReply::Accepted,1210);
        let mut e=evidence();e.selected=9;e.monotonic_ms=1209;
        assert_eq!(t.observe(&e,1220),Outcome::Unknown);
        let mut t=tracker();t.wire_reply(WireReply::Accepted,1210);e.monotonic_ms=1220;e.identity.session_generation+=1;
        assert_eq!(t.observe(&e,1230),Outcome::Unknown);
        let mut t=tracker();t.wire_reply(WireReply::Accepted,1210);
        assert_eq!(t.timeout(),Outcome::Unknown);
    }
}
