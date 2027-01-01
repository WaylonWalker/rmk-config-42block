"""Synthetic parser fixtures, independent from actual Windows executables."""
import importlib.util, pathlib, struct, unittest
spec=importlib.util.spec_from_file_location("winpackage",pathlib.Path(__file__).with_name("package.py"))
p=importlib.util.module_from_spec(spec);spec.loader.exec_module(p)
class Buffer:
    def __init__(self,data):self.data=data
    def read_bytes(self):return bytes(self.data)
def fixture():
    # One section mapping RVA 0x1000 -> file 0x200. Two import descriptors
    # (including null terminator) and two delay descriptors.
    b=bytearray(0x800);b[:2]=b"MZ";struct.pack_into("<I",b,0x3c,0x80)
    b[0x80:0x84]=b"PE\0\0";coff=0x84;opt=coff+20
    struct.pack_into("<HH",b,coff,0x8664,1);struct.pack_into("<H",b,coff+16,0xf0)
    struct.pack_into("<H",b,opt,0x20b);struct.pack_into("<I",b,opt+60,0x200)
    struct.pack_into("<I",b,opt+108,16)
    struct.pack_into("<II",b,opt+112+8,0x1000,40)
    struct.pack_into("<II",b,opt+112+13*8,0x1100,64)
    struct.pack_into("<IIII",b,opt+0xf0+8,0x600,0x1000,0x600,0x200)
    struct.pack_into("<IIIII",b,0x200,1,0,0,0x1200,0)
    struct.pack_into("<IIIIIIII",b,0x300,1,0x1220,0,0,0,0,0,0)
    b[0x400:0x400+13]=b"KERNEL32.dll\0"
    b[0x420:0x420+11]=b"USER32.dll\0"
    return b
class AuditTests(unittest.TestCase):
    def test_imports_and_delay(self):
        report=p.imports(Buffer(fixture()))
        self.assertEqual(report["machine"],"AMD64")
        self.assertEqual(report["imports"],["kernel32.dll"])
        self.assertEqual(report["delay_imports"],["user32.dll"])
    def test_bad_rva_and_path(self):
        b=fixture();struct.pack_into("<I",b,0x20c,0x9000)
        with self.assertRaises(ValueError):p.imports(Buffer(b))
        b=fixture();b[0x400:0x400+13]=b"..\\bad32.dll\0"
        with self.assertRaises(AssertionError):p.imports(Buffer(b))
    def test_bad_architecture_and_no_terminator(self):
        b=fixture();struct.pack_into("<H",b,0x84,0x14c)
        with self.assertRaises(AssertionError):p.imports(Buffer(b))
        b=fixture();struct.pack_into("<I",b,0x214,1)
        struct.pack_into("<I",b,0x220,0x1200)
        with self.assertRaises(ValueError):p.imports(Buffer(b))
if __name__=="__main__":unittest.main()
