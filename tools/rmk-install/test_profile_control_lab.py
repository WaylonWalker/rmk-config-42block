#!/usr/bin/env python3
import contextlib,fcntl,hashlib,importlib.machinery,importlib.util,io,json,os,pathlib,shutil,socket,subprocess,sys,tempfile,threading,time,unittest
HERE=pathlib.Path(__file__).resolve().parent
loader=importlib.machinery.SourceFileLoader("profile_helper",str(HERE/"profile-control-lab.py"))
spec=importlib.util.spec_from_loader(loader.name,loader);helper=importlib.util.module_from_spec(spec);loader.exec_module(helper)
TOKEN="0123456789abcdef0123456789abcdef"
class Owner:
    def __init__(self,root):
        self.CONFIG_DIR=root/"registry";self.CONFIG_DIR.mkdir(mode=0o700)
        lock=self.CONFIG_DIR/"registry.lock";lock.touch(mode=0o600);lock.chmod(0o600)
        self.config={"device":"tmk-sam","owner_identity":"rynk:fixture","ble_id":"\"fixture\""}
        self.sent=[];self.status_reads=0;self.verified=0;self.owned=True;self.peer_ok=True;self.rebind=False;self.behavior="normal";self.generation=7;self.errors=[]
    def owned_service(self):return self.owned
    def find_selected(self,profile):
        assert profile=="default";return dict(self.config)
    def all_configs(self):return {"default":dict(self.config)}
    def peer_json(self,command):
        assert command=="status";self.status_reads+=1
        return {"connected":True,"device":self.config["device"],"owner_identity":self.config["owner_identity"],"transport":"usb","session_generation":self.generation,"edit_session":None}
    def profile_control_verify_peer(self,stream):
        self.verified+=1;assert isinstance(stream,socket.socket)
        if not self.peer_ok:raise helper.Refusal("fake wrong peer")
        if self.rebind:self.config["owner_identity"]="rynk:other"
    @contextlib.contextmanager
    def managed_socket(self):
        client,server=socket.socketpair();server.settimeout(3)
        def serve():
            try:
                with server,server.makefile("rb") as reader:
                    raw=reader.readline(513)
                    if not raw:return
                    assert raw.startswith(b"profile-control ") and raw.endswith(b"\n") and len(raw)<=496
                    wire=json.loads(raw[len(b"profile-control "):])
                    assert set(wire)=={"schema","command"} and wire["schema"]==1
                    cmd=wire["command"];self.sent.append(cmd)
                    assert cmd["expected"]=={"product":"tmk-sam","serial":"rynk:fixture","generation":self.generation}
                    base={"schema":1,"automatic_retry":False,"device":"tmk-sam","generation":self.generation,"transport":"usb"}
                    if self.behavior=="lost":return
                    if self.behavior=="refused":
                        result={"schema":1,"status":"refused","switch_attempted":False,"accepted":False,"verified":False,"automatic_retry":False}
                    elif cmd["op"]=="inspect":
                        assert set(cmd)=={"op","expected"}
                        result={**base,"status":"inspect","current":0,"host_profile_count":3,"bonded_host_profiles":[0,1],"switch_attempted":False,"verified":True}
                    elif cmd["op"]=="preview":
                        assert set(cmd)=={"op","expected","target"} and cmd["target"]==1
                        result={**base,"status":"preview","from":0,"requested":1,"token":TOKEN,"expires_in_seconds":15,"switch_attempted":False,"verified":False}
                    else:
                        assert set(cmd)=={"op","expected","target","token"} and cmd["target"]==1 and cmd["token"]==TOKEN
                        result={**base,"status":"verified","from":0,"requested":1,"observed":0 if self.behavior=="bad_readback" else 1,"switch_attempted":True,"accepted":True,"verified":True}
                    result["unknown_private_echo"]="rynk:do-not-forward"
                    if self.behavior=="wrong_generation":result["generation"]+=1
                    server.sendall((json.dumps(result)+"\n").encode())
            except Exception as e:self.errors.append(str(e))
        worker=threading.Thread(target=serve);worker.start()
        try:yield client
        finally:
            client.close();worker.join(4);assert not worker.is_alive() and not self.errors,self.errors
class Consent(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory();self.o=Owner(pathlib.Path(self.tmp.name))
    def tearDown(self):self.tmp.cleanup()
    def test_exact_typed_preview_and_confirm_redacted(self):
        i=helper.run(self.o,"inspect","default");self.assertEqual(i["bonded_host_profiles"],[0,1])
        p=helper.run(self.o,"preview","default",1);self.assertEqual(p["status"],"preview");self.assertEqual(p["token"],TOKEN);self.assertEqual(p["generation"],7);self.assertFalse(p["switch_attempted"])
        v=helper.run(self.o,"confirm","default",1,7,TOKEN,True);self.assertEqual(v["status"],"verified");self.assertEqual(v["observed"],1)
        self.assertEqual([x["op"] for x in self.o.sent],["inspect","preview","confirm"]);self.assertNotIn("rynk:",json.dumps([i,p,v]))
        self.assertEqual(self.o.verified,3)
    def test_no_explicit_consent_or_unknown_fields_never_send(self):
        for args in [("confirm","default",1,7,TOKEN,False),("confirm","default",1,8,TOKEN,True),("confirm","default",1,7,"bad",True),("preview","bad-profile",1),("preview","default",256),("inspect","default",0),("preview","default",1,7)]:
            self.assertEqual(helper.run(self.o,*args)["status"],"refused")
        self.assertEqual(self.o.sent,[])
        with contextlib.redirect_stdout(io.StringIO()) as out:
            rc=helper.main(["confirm","--profile","default","--slot","1","--generation","7","--token",TOKEN],self.o)
        self.assertNotEqual(rc,0);self.assertEqual(json.loads(out.getvalue())["status"],"refused");self.assertEqual(self.o.sent,[])
    def test_live_peer_and_enrollment_recheck(self):
        self.o.peer_ok=False;self.assertEqual(helper.run(self.o,"preview","default",1)["status"],"refused");self.assertEqual(self.o.sent,[])
        self.o.peer_ok=True;self.o.rebind=True;self.assertEqual(helper.run(self.o,"confirm","default",1,7,TOKEN,True)["status"],"refused");self.assertEqual(self.o.sent,[])
    def test_lost_or_unverified_receipt_holds_never_resends(self):
        for behavior in ("lost","bad_readback","wrong_generation"):
            self.o.behavior=behavior;before=len(self.o.sent)
            r=helper.run(self.o,"confirm","default",1,7,TOKEN,True);self.assertEqual(r["status"],"hold");self.assertFalse(r["automatic_retry"]);self.assertIsNone(r["accepted"]);self.assertEqual(len(self.o.sent),before+1)
        self.o.behavior="refused";r=helper.run(self.o,"confirm","default",1,7,TOKEN,True);self.assertEqual(r["status"],"refused");self.assertFalse(r["switch_attempted"])
    def test_existing_registry_lock_and_owned_service_required(self):
        fd=os.open(self.o.CONFIG_DIR/"registry.lock",os.O_RDWR)
        try:
            fcntl.flock(fd,fcntl.LOCK_EX|fcntl.LOCK_NB);self.assertEqual(helper.run(self.o,"preview","default",1)["status"],"refused")
        finally:os.close(fd)
        self.o.owned=False;self.assertEqual(helper.run(self.o,"preview","default",1)["status"],"refused");self.assertEqual(self.o.sent,[])
    def test_exact_running_peer_executable_pin_linux(self):
        root=pathlib.Path(self.tmp.name);exe=root/"synthetic-python";shutil.copy2(sys.executable,exe);exe.chmod(0o755)
        digest=hashlib.sha256(exe.read_bytes()).hexdigest();path=root/"peer.sock"
        script="import socket,sys; s=socket.socket(socket.AF_UNIX,socket.SOCK_STREAM);s.bind(sys.argv[1]);s.listen(1);c,_=s.accept();assert c.recv(1)==b'';c.close();s.close()"
        proc=subprocess.Popen([str(exe),"-c",script,str(path)],env={**os.environ,"PYTHONHOME":sys.prefix},stdout=subprocess.DEVNULL,stderr=subprocess.PIPE)
        try:
            until=time.monotonic()+5
            while not path.exists() and proc.poll() is None and time.monotonic()<until:time.sleep(.02)
            if not(path.exists() and proc.poll() is None):
                reason=proc.stderr.read().decode(errors="replace") if proc.poll() is not None and proc.stderr else "socket absent"
                if os.environ.get("GITHUB_ACTIONS")!="true" and "PermissionError" in reason and "Operation not permitted" in reason:
                    self.skipTest("Local sandbox disallows child process socket creation; hosted CI must run this proof")
                self.fail("synthetic peer startup: "+reason)
            with socket.socket(socket.AF_UNIX,socket.SOCK_STREAM) as stream:
                stream.connect(str(path))
                with self.assertRaises(helper.Refusal):helper.verify_feature_peer(stream,"0"*64)
                helper.verify_feature_peer(stream,digest)
            self.assertEqual(proc.wait(5),0)
        finally:
            if proc.poll() is None:proc.kill();proc.wait()
            if proc.stderr:proc.stderr.close()
    def test_exact_private_marker_pins_real_reviewed_owner_source(self):
        source_names=("tmk-rmk-owner","tmk-rmk-owner.service","tmk-rmk-owner@.service")
        if not all((HERE/n).is_file() for n in source_names):
            if os.environ.get("GITHUB_ACTIONS")!="true":
                self.skipTest("Local helper-only fixture lacks adjacent exact owner sources; mandatory on hosted checkout")
            self.fail("Exact adjacent owner source files absent")
        root=pathlib.Path(self.tmp.name)/"component";root.mkdir(mode=0o700)
        for n in (*source_names,"profile-control-lab.py"):
            shutil.copy2(HERE/n,root/n)
        digest=lambda n:hashlib.sha256((root/n).read_bytes()).hexdigest()
        self.assertEqual(digest("tmk-rmk-owner"),helper.OWNER_SHA256)
        marker={"schema":1,"component":"profile-control-lab","wire_protocol":"0.4","reviewed_base":helper.REVIEWED_BASE,
                "qualification_commit":"a"*40,"owner_sha256":helper.OWNER_SHA256,"helper_sha256":digest("profile-control-lab.py"),
                "backend_sha256":"b"*64,"unit_sha256":helper.UNITS}
        path=root/helper.MARKER;path.write_text(json.dumps(marker));path.chmod(0o600)
        loader=importlib.machinery.SourceFileLoader("fixture_exact_component",str(root/"profile-control-lab.py"))
        spec=importlib.util.spec_from_loader(loader.name,loader);component=importlib.util.module_from_spec(spec);loader.exec_module(component)
        reviewed=component.load_reviewed_owner()
        self.assertTrue(callable(reviewed.managed_socket) and callable(reviewed.profile_control_verify_peer))
        # No service/peer functions were invoked; reject altered source bytes
        # and marker mode before loading anything else.
        path.chmod(0o644)
        with self.assertRaises(component.Refusal):component.load_reviewed_owner()
        path.chmod(0o600);p=root/"tmk-rmk-owner.service";p.write_bytes(p.read_bytes()+b"\n# changed\n")
        with self.assertRaises(component.Refusal):component.load_reviewed_owner()
    def test_normal_checkout_missing_private_optional_marker_refuses(self):
        before=helper.HERE;helper.HERE=pathlib.Path(self.tmp.name)
        try:
            with self.assertRaises((OSError,helper.Refusal)):helper.load_reviewed_owner()
        finally:helper.HERE=before
if __name__=="__main__":unittest.main()
