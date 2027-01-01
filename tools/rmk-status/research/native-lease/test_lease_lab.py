import os,pathlib,subprocess,sys,tempfile,unittest,uuid
import lease_lab as lab

class LeaseTests(unittest.TestCase):
    def setUp(self):
        self.temp=tempfile.TemporaryDirectory()
        self.path=pathlib.Path(self.temp.name)/"runtime"
        self.path.mkdir(mode=0o700)
        self.key=lab.lease_key("protocol","synthetic-"+uuid.uuid4().hex)
    def tearDown(self):self.temp.cleanup()
    def command(self,action,key):
        return [sys.executable,str(pathlib.Path(lab.__file__).resolve()),action,str(self.path),key]
    def test_contention_independent_key_and_normal_release(self):
        with lab.reserve(self.path,self.key) as held:
            held.fence()
            with self.assertRaises(lab.Refused):lab.reserve(self.path,self.key)
            duplicate=subprocess.run(self.command("probe",self.key),timeout=10)
            self.assertEqual(duplicate.returncode,3)
            other=subprocess.run(self.command("probe",lab.lease_key("protocol","other-"+uuid.uuid4().hex)),timeout=10)
            self.assertEqual(other.returncode,0)
        with self.assertRaises(lab.Refused):held.fence()
        self.assertEqual(subprocess.run(self.command("probe",self.key),timeout=10).returncode,0)
    def test_process_crash_releases_kernel_reservation(self):
        owner=subprocess.Popen(self.command("hold",self.key),stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True)
        try:
            # Read the fixture's readiness only; CI has a hard job timeout.
            self.assertEqual(owner.stdout.readline().strip(),"READY")
            self.assertEqual(subprocess.run(self.command("probe",self.key),timeout=10).returncode,3)
            owner.kill();owner.wait(timeout=10)
            self.assertEqual(subprocess.run(self.command("probe",self.key),timeout=10).returncode,0)
        finally:
            if owner.poll() is None:owner.kill();owner.wait(timeout=10)
            owner.stdin.close();owner.stdout.close()
    @unittest.skipIf(sys.platform=="win32","POSIX file policy is separate from Windows object policy")
    def test_file_symlink_hardlink_and_wrong_mode_refused(self):
        path=self.path/("lease-"+self.key)
        original=self.path/"original";original.write_text("keep")
        original.chmod(0o600)
        path.symlink_to(original)
        with self.assertRaises(lab.Refused):lab.reserve(self.path,self.key)
        self.assertEqual(original.read_text(),"keep")
        path.unlink();os.link(original,path)
        with self.assertRaises(lab.Refused):lab.reserve(self.path,self.key)
        path.unlink();path.touch(mode=0o644);path.chmod(0o644)
        with self.assertRaises(lab.Refused):lab.reserve(self.path,self.key)
    @unittest.skipIf(sys.platform=="win32","POSIX file policy is separate from Windows object policy")
    def test_inode_fence_detects_replacement(self):
        path=self.path/("lease-"+self.key)
        with lab.reserve(self.path,self.key) as held:
            path.rename(self.path/"replaced")
            path.touch(mode=0o600)
            with self.assertRaises(lab.Refused):held.fence()
        # Lab never removes/replaces any named path on release.
        self.assertTrue(path.exists())
    @unittest.skipIf(sys.platform=="win32","POSIX file policy is separate from Windows object policy")
    def test_unsafe_root_and_noninherited_fd(self):
        link=pathlib.Path(self.temp.name)/"link";link.symlink_to(self.path,target_is_directory=True)
        with self.assertRaises(lab.Refused):lab.reserve(link,self.key)
        self.path.chmod(0o755)
        with self.assertRaises(lab.Refused):lab.reserve(self.path,self.key)
        self.path.chmod(0o700)
        with lab.reserve(self.path,self.key) as held:
            self.assertFalse(os.get_inheritable(held.lock))
            self.assertFalse(os.get_inheritable(held.directory))
    def test_exact_identity_and_opaque_names(self):
        expected=lab.Evidence("tmk-sam","rynk:123456","synthetic-endpoint",0x4c4b,0x4643,"usb")
        lab.verify_identity(expected,expected)
        for other in [
            lab.Evidence("tmk-sam","rynk:654321","synthetic-endpoint",0x4c4b,0x4643,"usb"),
            lab.Evidence("tmk-sam","rynk:123456","different-endpoint",0x4c4b,0x4643,"usb"),
            lab.Evidence("tmk-sam","rynk:123456","synthetic-endpoint",0x4c4b,0x1234,"usb"),
            lab.Evidence("tmk-sam","rynk:123456","synthetic-endpoint",0x4c4b,0x4643,"ble"),
        ]:
            with self.assertRaises(lab.Refused):lab.verify_identity(expected,other)
        self.assertNotIn(expected.serial,lab.lease_key("protocol",expected.product,expected.serial))
        with self.assertRaises(lab.Refused):lab.lease_key("protocol","bad\n")
        with self.assertRaises(lab.Refused):lab.reserve(self.path,"../../other")

if __name__=="__main__":unittest.main()
