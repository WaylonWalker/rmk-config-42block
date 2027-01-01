import pathlib
import tempfile
import unittest
import tmk_factory as f
import tmk_factory_build as b
from test_factory import example,ROOT

class BuildPlanTests(unittest.TestCase):
    def test_recipe_and_toolchain_partition(self):
        with tempfile.TemporaryDirectory() as tmp:
            a=pathlib.Path(tmp)/"a";c=pathlib.Path(tmp)/"c";d=pathlib.Path(tmp)/"d"
            f.stage(example(),ROOT,a)
            f.stage(example(),ROOT,c)
            changed=example();changed["identity"]["product_name"]="changed"
            f.stage(changed,ROOT,d)
            plan=lambda p,v="1.93.0":b.plan(p,v,"x86_64-unknown-linux-gnu","0.1.10")
            x=plan(a)
            self.assertEqual(x,plan(c))
            self.assertNotEqual(x["cache_key"],plan(d)["cache_key"])
            self.assertNotEqual(x["cache_key"],plan(a,"1.94.0")["cache_key"])
            self.assertFalse(x["prebuilt_reuse"])
            self.assertFalse(x["flash_authority"])
            self.assertIn("--locked",x["argv"])
    def test_tamper_and_unpinned(self):
        with tempfile.TemporaryDirectory() as tmp:
            a=pathlib.Path(tmp)/"a"
            f.stage(example(),ROOT,a)
            with self.assertRaises(ValueError):b.plan(a,"stable","x86_64-unknown-linux-gnu","0.1.10")
            (a/"keyboard.toml").write_text("corrupt")
            with self.assertRaises(ValueError):b.plan(a,"1.93.0","x86_64-unknown-linux-gnu","0.1.10")

    def test_compatible_identity_and_lock(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=pathlib.Path(tmp)
            a=root/"a";d=root/"d"
            f.stage(example(),ROOT,a)
            changed=example();changed["keymap"][0][0]="D"
            f.stage(changed,ROOT,d)
            p=lambda x:b.plan(x,"1.101.0","x86_64-unknown-linux-gnu","0.1.12")
            self.assertEqual(b.compatible_key(p(a),{"test":"actual"}),b.compatible_key(p(d),{"test":"actual"}))
            self.assertNotEqual(b.compatible_key(p(a),{"test":"actual"}),b.compatible_key(p(a),{"test":"different"}))
            lock=root/"build.lock"
            with b.cache_lock(lock):
                with self.assertRaises(ValueError):
                    with b.cache_lock(lock):self.fail("second lock acquired")
                self.assertTrue(lock.exists())
            self.assertFalse(lock.exists())
            lock.mkdir()
            with self.assertRaises(ValueError):
                with b.cache_lock(lock):self.fail("stale lock auto-removed")
            self.assertTrue(lock.exists())
    def test_uncertain_state_requires_rebuild(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=pathlib.Path(tmp); state=root/"state"; elf=root/"elf"
            elf.write_bytes(b"exact")
            self.assertFalse(b.can_reuse_root(state,elf,"recipe",root))
            b.atomic_write(state,f.canonical({"status":"building","recipe_key":"recipe"}))
            self.assertFalse(b.can_reuse_root(state,elf,"recipe",root))
            b.atomic_write(state,f.canonical({"status":"complete","recipe_key":"recipe","source_path":str(root),"elf_sha256":b.hash_bytes(b"exact")}))
            self.assertTrue(b.can_reuse_root(state,elf,"recipe",root))
            self.assertFalse(b.can_reuse_root(state,elf,"other",root))
            elf.write_bytes(b"changed")
            self.assertFalse(b.can_reuse_root(state,elf,"recipe",root))

if __name__=="__main__":
    unittest.main()
