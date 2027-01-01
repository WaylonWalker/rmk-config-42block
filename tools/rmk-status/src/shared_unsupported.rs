//! Non-Linux platform capability boundary. There is intentionally no owner
//! or lease implementation until native peer authentication and ownership
//! lifetimes are separately qualified. No successful no-op lease.
use super::{Options,Transport};

pub(super) const REASON: &str = "Discovery-only platform preview: use --transport usb --list. Device sessions and managed ownership need a qualified platform-native lease.";

pub(super) mod bound {
    use super::{Transport,REASON};
    #[derive(Debug)]
    pub(crate) enum BoundSelection {}
    impl BoundSelection {
        pub(crate) fn new(_:String,_:String,_:Transport)->Result<Self,String>{
            Err(REASON.into())
        }
        pub(crate) fn expected_serial(&self)->&str{ match *self {} }
    }
}

#[derive(Debug)]
pub(super) enum EphemeralLease {}
pub(super) fn ephemeral_lease(_: &str)->Result<EphemeralLease,String>{
    Err(REASON.into())
}
pub(super) async fn serve(_: &Options)->Result<(),String>{Err(REASON.into())}
pub(super) async fn client(_: &Options)->Result<(),String>{Err(REASON.into())}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_platform_lease_or_guarded_binding_can_be_created(){
        assert!(ephemeral_lease("fixture").is_err());
        assert!(bound::BoundSelection::new("tmk".into(),"rynk:fixture".into(),Transport::Usb).is_err());
    }
}
