//! Source-only optional Rynk hardware-passport read core.
//! No wire command identifier is assigned, no device/USB/BLE code, no storage,
//! unlock, mutation or enrollment. A future reviewed adapter supplies the
//! compiled public record and its SHA-256 from the same build receipt.
#![no_std]

pub const RECORD_BYTES:usize=224;
pub const RECORD_SCHEMA:u16=1;
// Deliberate conservative Postcard budgeting (including Result tag):
// info <= 42 bytes, require 48; chunk <= 1+3+3+1+N, reserve 8.
pub const MIN_RESPONSE_PAYLOAD:u16=48;
pub const MAX_CHUNK:u8=64;
pub const CHUNK_OVERHEAD:u16=8;

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum ReadError{UnsupportedPayload,CorruptRecord,InvalidRange}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Info{
    pub extension_major:u8,
    pub extension_minor:u8,
    pub record_schema:u16,
    pub record_bytes:u16,
    pub record_sha256:[u8;32],
    pub max_chunk:u8,
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Chunk{
    pub offset:u16,
    pub total_bytes:u16,
    pub length:u8,
    pub bytes:[u8;MAX_CHUNK as usize],
}
impl Chunk{
    // Future typed wire adapter serializes only this prefix as bounded Vec,
    // never all padded array bytes and never reads a flash address.
    pub fn slice(&self)->&[u8]{&self.bytes[..usize::from(self.length)]}
}
pub struct PublicPassport<'a>{
    record:&'a [u8;RECORD_BYTES],
    sha256:[u8;32],
}
fn crc32(bytes:&[u8])->u32{
    let mut crc=!0u32;
    for b in bytes{crc^=u32::from(*b);for _ in 0..8{crc=(crc>>1)^((0u32.wrapping_sub(crc&1))&0xedb88320);}}
    !crc
}
fn zero(bytes:&[u8])->bool{bytes.iter().all(|b|*b==0)}
fn le32(b:&[u8])->u32{u32::from_le_bytes(b.try_into().unwrap())}
fn lei32(b:&[u8])->i32{i32::from_le_bytes(b.try_into().unwrap())}
fn public_fields_valid(raw:&[u8;RECORD_BYTES])->bool{
    let flags=raw[8];
    if flags&!31!=0||raw[11]!=0||!zero(&raw[34..36])||!zero(&raw[204..220])||
        zero(&raw[12..28])||le32(&raw[28..32])==0{return false}
    let part=usize::from(raw[32]);let name=usize::from(raw[33]);
    if !(1..=24).contains(&part)||!(1..=32).contains(&name)||
        !zero(&raw[36+part..60])||!zero(&raw[60+name..92])||
        !raw[36..36+part].iter().all(|b|b.is_ascii_alphanumeric()||matches!(*b,b'-'|b'_'|b'.')){return false}
    let Ok(name)=core::str::from_utf8(&raw[60..60+name])else{return false};
    if name.trim()!=name||name.chars().any(|c|c.is_control()||matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')){return false}
    // Reject any private/unknown payload hidden in an absent field, reserved
    // byte, name padding, or a half-present catalog+geometry lookup pair.
    for (flag,start) in [(1,92),(2,124),(4,156)]{
        if (flags&flag!=0)==zero(&raw[start..start+32]){return false}
    }
    if (flags&1!=0)!=(flags&2!=0){return false}
    if flags&8==0{return flags&16==0&&zero(&raw[9..11])&&zero(&raw[188..204])}
    if flags&3!=3||raw[9]!=1||!(1..=4).contains(&raw[10]){return false}
    let x=lei32(&raw[188..192]);let y=lei32(&raw[192..196]);let z=lei32(&raw[196..200]);let yaw=le32(&raw[200..204]);
    x.unsigned_abs()<=1_000_000&&y.unsigned_abs()<=1_000_000&&z.unsigned_abs()<=1_000_000&&
        (flags&16!=0||z==0)&&yaw<360_000
}
impl<'a> PublicPassport<'a>{
    pub fn new(record:&'a [u8;RECORD_BYTES],compiled_sha256:[u8;32])->Result<Self,ReadError>{
        // Only an immutable exact-build reference; not an arbitrary pointer,
        // a user-supplied record, signature or device identity.
        if record[..4]!=*b"TMKH"||u16::from_le_bytes([record[4],record[5]])!=RECORD_SCHEMA||
            usize::from(u16::from_le_bytes([record[6],record[7]]))!=RECORD_BYTES||
            u32::from_le_bytes(record[220..224].try_into().unwrap())!=crc32(&record[..220])||
            compiled_sha256==[0;32]||!public_fields_valid(record){return Err(ReadError::CorruptRecord)}
        Ok(Self{record,sha256:compiled_sha256})
    }
    fn limit(payload:u16)->Result<u8,ReadError>{
        if payload<MIN_RESPONSE_PAYLOAD{return Err(ReadError::UnsupportedPayload)}
        Ok((payload-CHUNK_OVERHEAD).min(u16::from(MAX_CHUNK)) as u8)
    }
    pub fn info(&self,payload:u16)->Result<Info,ReadError>{
        Ok(Info{extension_major:1,extension_minor:0,record_schema:RECORD_SCHEMA,record_bytes:RECORD_BYTES as u16,
            record_sha256:self.sha256,max_chunk:Self::limit(payload)?})
    }
    pub fn read(&self,payload:u16,offset:u16,length:u8)->Result<Chunk,ReadError>{
        let limit=Self::limit(payload)?;
        let from=usize::from(offset);let length_usize=usize::from(length);
        let end=from.checked_add(length_usize).ok_or(ReadError::InvalidRange)?;
        if length==0||length>limit||end>RECORD_BYTES{return Err(ReadError::InvalidRange)}
        let mut bytes=[0u8;MAX_CHUNK as usize];
        bytes[..length_usize].copy_from_slice(&self.record[from..end]);
        Ok(Chunk{offset,total_bytes:RECORD_BYTES as u16,length,bytes})
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    fn rec()->[u8;RECORD_BYTES]{
        let mut raw=[0u8;RECORD_BYTES];
        raw[..4].copy_from_slice(b"TMKH");raw[4..6].copy_from_slice(&1u16.to_le_bytes());raw[6..8].copy_from_slice(&(RECORD_BYTES as u16).to_le_bytes());
        for (i,b) in raw[12..28].iter_mut().enumerate(){*b=(i+1) as u8}
        raw[28..32].copy_from_slice(&1u32.to_le_bytes());raw[32]=4;raw[33]=4;
        raw[36..40].copy_from_slice(b"TEST");raw[60..64].copy_from_slice(b"Test");
        let checksum=crc32(&raw[..220]);raw[220..224].copy_from_slice(&checksum.to_le_bytes());raw
    }
    #[test]fn exact_page_limits_and_roundtrip(){
        let raw=rec();let provider=PublicPassport::new(&raw,[1;32]).unwrap();
        let info=provider.info(48).unwrap();assert_eq!(info.max_chunk,40);
        assert_eq!(provider.info(72).unwrap().max_chunk,64);
        assert_eq!(provider.info(u16::MAX).unwrap().max_chunk,64);
        let mut reconstructed=[0u8;RECORD_BYTES];let mut offset=0;
        while offset<RECORD_BYTES{
            let n=(RECORD_BYTES-offset).min(info.max_chunk as usize);
            let chunk=provider.read(48,offset as u16,n as u8).unwrap();
            assert_eq!(usize::from(chunk.offset),offset);
            reconstructed[offset..offset+n].copy_from_slice(chunk.slice());
            offset+=n;
        }
        assert_eq!(reconstructed,raw)
    }
    #[test]fn payload_and_ranges_refuse(){
        let raw=rec();let p=PublicPassport::new(&raw,[3;32]).unwrap();
        assert_eq!(p.info(47),Err(ReadError::UnsupportedPayload));
        for (o,l) in [(0,0),(0,41),(224,1),(223,2),(u16::MAX,1)]{
            assert_eq!(p.read(48,o,l),Err(ReadError::InvalidRange));
        }
        assert_eq!(p.read(48,223,1).unwrap().slice(),&raw[223..]);
    }
    #[test]fn explicit_known_reference_and_anchor_accepted(){
        let mut raw=rec();raw[8]=15;raw[9]=1;raw[10]=1;
        raw[92..124].fill(1);raw[124..156].fill(2);raw[156..188].fill(3);
        raw[188..192].copy_from_slice(&12000i32.to_le_bytes());
        raw[192..196].copy_from_slice(&(-1000i32).to_le_bytes());
        raw[200..204].copy_from_slice(&90000u32.to_le_bytes());
        let checksum=crc32(&raw[..220]);raw[220..224].copy_from_slice(&checksum.to_le_bytes());
        assert!(PublicPassport::new(&raw,[1;32]).is_ok());
        raw[10]=5;let checksum=crc32(&raw[..220]);raw[220..224].copy_from_slice(&checksum.to_le_bytes());
        assert!(matches!(PublicPassport::new(&raw,[1;32]),Err(ReadError::CorruptRecord)));
    }
    #[test]fn public_padding_and_absence_cannot_carry_hidden_bytes(){
        for index in [11usize,34,204,219,40,80,92,124,156,188,196,203]{
            let mut raw=rec();raw[index]=1;
            let checksum=crc32(&raw[..220]);raw[220..224].copy_from_slice(&checksum.to_le_bytes());
            assert!(matches!(PublicPassport::new(&raw,[1;32]),Err(ReadError::CorruptRecord)),"offset {index}");
        }
    }
    #[test]fn malformed_record_refuses_and_no_mutation(){
        let mut raw=rec();raw[40]^=1;
        assert!(matches!(PublicPassport::new(&raw,[1;32]),Err(ReadError::CorruptRecord)));
        assert!(matches!(PublicPassport::new(&rec(),[0;32]),Err(ReadError::CorruptRecord)));
    }
}
