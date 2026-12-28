//! Experimental foreground-only native BLE diagnostic. No app UI, firmware or writes.
use std::{future::Future, time::Duration};
use tokio::sync::oneshot;

const VID: u16 = 0x4c4b;
const PID: u16 = 0x4643;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpectedIdentity {
    product: String,
    serial: String,
}
impl ExpectedIdentity {
    pub fn new(product: String, serial: String) -> Result<Self, String> {
        if product.trim().is_empty() || !valid_serial(&serial) {
            return Err("Enter the exact firmware product and non-default Rynk serial".into());
        }
        Ok(Self { product, serial })
    }
    fn verify(&self, vid: u16, pid: u16, product: &str, serial: &str) -> Result<(), String> {
        if vid != VID || pid != PID || product != self.product || serial != self.serial {
            return Err("Selected BLE identity does not match expected TMK descriptor".into());
        }
        Ok(())
    }
}
fn valid_serial(serial: &str) -> bool {
    serial.strip_prefix("rynk:").is_some_and(|x| {
        (1..=27).contains(&x.len()) && x.bytes().all(|b| (33..=126).contains(&b))
            && !x.eq_ignore_ascii_case("RMK")
    })
}
fn exact_index<'a>(ids: impl Iterator<Item = &'a str>, selected: &str) -> Result<usize, String> {
    let matches: Vec<_> = ids.enumerate().filter_map(|(i, v)| (v == selected).then_some(i)).collect();
    match matches.as_slice() { [i] => Ok(*i), _ => Err("Select exactly one current OS device identifier".into()) }
}
async fn one_shot<T>(
    work: impl Future<Output = Result<T, String>>,
    cleanup: impl Future<Output = Result<(), String>>,
    cancel: oneshot::Receiver<()>,
    work_limit: Duration,
    close_limit: Duration,
) -> Result<T, String> {
    let result = tokio::select! {
        biased;
        _ = cancel => Err("Probe cancelled".into()),
        r = tokio::time::timeout(work_limit, work) => r.unwrap_or_else(|_| Err("Probe timed out".into())),
    };
    match tokio::time::timeout(close_limit, cleanup).await {
        Ok(Ok(())) => result,
        _ => Err("Local BLE close unconfirmed; stop testing, do not retry automatically".into()),
    }
}

#[cfg(any(target_os = "ios", target_os = "macos"))]
pub mod apple;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn identity_and_picker_are_exact() {
        let e = ExpectedIdentity::new("shortblock".into(), "rynk:abc".into()).unwrap();
        assert!(e.verify(VID, PID, "shortblock", "rynk:abc").is_ok());
        assert!(e.verify(VID, PID, "shortblock_2", "rynk:abc").is_err());
        assert!(e.verify(VID, PID, "shortblock", "rynk:other").is_err());
        assert!(e.verify(0, PID, "shortblock", "rynk:abc").is_err());
        assert!(ExpectedIdentity::new("shortblock".into(), "rynk:RMK".into()).is_err());
        assert!(ExpectedIdentity::new("shortblock".into(), "rynk:a b".into()).is_err());
        assert_eq!(exact_index(["id1", "id2"].into_iter(), "id2").unwrap(), 1);
        assert!(exact_index(["id1", "id1"].into_iter(), "id1").is_err());
        assert!(exact_index(["id1"].into_iter(), "id").is_err());
    }
    #[tokio::test]
    async fn cancelled_or_timed_out_work_still_closes() {
        let (_tx, rx) = oneshot::channel();
        let closed = std::cell::Cell::new(false);
        let r: Result<(), _> = one_shot(
            std::future::pending(),
            async { closed.set(true); Ok(()) },
            rx, Duration::from_millis(1), Duration::from_secs(1)).await;
        assert!(r.unwrap_err().contains("timed out"));
        assert!(closed.get());
        let (tx, rx) = oneshot::channel(); tx.send(()).unwrap(); closed.set(false);
        let r: Result<(), _> = one_shot(std::future::pending(),
            async { closed.set(true); Ok(()) }, rx, Duration::from_secs(1), Duration::from_secs(1)).await;
        assert!(r.unwrap_err().contains("cancelled")); assert!(closed.get());
    }
    #[tokio::test]
    async fn failed_close_never_reports_success() {
        let (_tx, rx) = oneshot::channel();
        let r = one_shot(async { Ok(42) }, std::future::pending(), rx,
            Duration::from_secs(1), Duration::from_millis(1)).await;
        assert!(r.unwrap_err().contains("close unconfirmed"));
    }
}
