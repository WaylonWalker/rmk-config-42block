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

if __name__=="__main__":
    unittest.main()
