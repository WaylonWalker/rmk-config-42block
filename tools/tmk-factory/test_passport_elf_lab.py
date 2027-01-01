#!/usr/bin/env python3
"""Pure host synthetic tests for immutable public hardware passport."""
import copy,struct,unittest
import passport_elf_lab as p

def fake_elf(rec):
    raw=bytearray(560);raw[:6]=b"\x7fELF\x01\x01"
    struct.pack_into("<HHI",raw,16,2,40,1);struct.pack_into("<II",raw,28,52,440)
    struct.pack_into("<6H",raw,40,52,32,1,40,3,2)
    struct.pack_into("<8I",raw,52,1,128,0x2000,0x2000,len(rec),len(rec),4,4)
    raw[128:128+len(rec)]=rec
    names=b"\0"+p.SECTION+b"\0.shstrtab\0";raw[360:360+len(names)]=names
    struct.pack_into("<10I",raw,480,1,1,2,0x2000,128,len(rec),0,0,4,0)
    struct.pack_into("<10I",raw,520,len(p.SECTION)+2,3,0,0,360,len(names),0,0,1,0)
    return raw

class Passport(unittest.TestCase):
    def test_exact_roundtrip_and_truly_absent_anchor(self):
        unknown,known=p.synthetic_pair()
        for meta in (unknown,known):
            rec=p.encode(meta);self.assertEqual(len(rec),224);self.assertEqual(p.decode(rec),meta)
        absent=p.encode(unknown)
        self.assertEqual(absent[8:11],bytes(3));self.assertEqual(absent[188:204],bytes(16))
        self.assertEqual(p.crc(b"123456789"),0xcbf43926)
        self.assertNotEqual(p.encode(known),absent)
    def test_public_subset_no_private_identity_metadata(self):
        u,k=p.synthetic_pair()
        for name in ("unit_id","controller_serial","ble_name","keymap","config_backup","build_recipe"):
            x=dict(k,**{name:"private"});self.assertRaises(ValueError,p.encode,x)
        changed=copy.deepcopy(k);changed["geometry_sha256"]=None
        self.assertRaises(ValueError,p.encode,changed)
        changed=dict(u,usb_anchor=k["usb_anchor"])
        self.assertRaises(ValueError,p.encode,changed)
    def test_corruption_unknown_version_and_noncanonical_absence_refused(self):
        raw=bytearray(p.encode(p.synthetic_pair()[0]));raw[80]^=1
        self.assertRaises(ValueError,p.decode,bytes(raw))
        raw=bytearray(p.encode(p.synthetic_pair()[0]));raw[4]=2;struct.pack_into("<I",raw,220,p.crc(raw[:220]))
        self.assertRaises(ValueError,p.decode,bytes(raw))
        raw=bytearray(p.encode(p.synthetic_pair()[0]));raw[188]=1;struct.pack_into("<I",raw,220,p.crc(raw[:220]))
        self.assertRaises(ValueError,p.decode,bytes(raw))
    def test_linked_readonly_exact_flash_bounds(self):
        rec=p.encode(p.synthetic_pair()[1]);raw=fake_elf(rec);r=p.section_receipt(bytes(raw),rec)
        self.assertEqual(r["section_address"],0x2000);self.assertFalse(r["flash_authority"])
        for off,value in ((488,3),(492,0xA0000),(64,0xA0000),(76,6),(496,129)):
            bad=bytearray(raw);struct.pack_into("<I",bad,off,value)
            self.assertRaises(ValueError,p.section_receipt,bytes(bad),rec)
        bad=bytearray(raw);bad[128]^=1;self.assertRaises(ValueError,p.section_receipt,bytes(bad),rec)

if __name__=="__main__":unittest.main()
