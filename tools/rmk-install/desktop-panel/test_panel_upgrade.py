#!/usr/bin/env python3
"""Test the actual immutable previous archive with the current installer."""
import hashlib,io,os,pathlib,subprocess,sys,tarfile,tempfile,importlib.machinery,importlib.util
HERE=pathlib.Path(__file__).resolve().parent
SOURCE="tmk-desktop-panel-72c842c2f0c1/"
EXPECTED="3c0330f0b4777b4b16cd77d0d6fdcd1fe63f8147b84569a3b246b17127cbbdfc"
def main():
    raw=pathlib.Path(sys.argv[1]).read_bytes()
    assert hashlib.sha256(raw).hexdigest()==EXPECTED
    with tempfile.TemporaryDirectory() as d:
        root=pathlib.Path(d);prior=root/"prior";prior.mkdir()
        with tarfile.open(fileobj=io.BytesIO(raw)) as t:
            for m in t.getmembers():
                if m.isdir():continue
                assert m.isfile() and m.name.startswith(SOURCE)
                rel=pathlib.PurePosixPath(m.name[len(SOURCE):]);assert ".." not in rel.parts and not rel.is_absolute()
                p=prior/rel;p.parent.mkdir(parents=True,exist_ok=True)
                p.write_bytes(t.extractfile(m).read());p.chmod(m.mode)
        def test_home(name):
            home=root/name;home.mkdir()
            env=dict(os.environ,HOME=str(home),XDG_DATA_HOME=str(home/"data"),XDG_CONFIG_HOME=str(home/"config"),PATH=str(home/".local/bin")+":"+os.environ["PATH"])
            def cmd(src,*args,ok=True):
                r=subprocess.run([sys.executable,str(src/"install-panel"),*args],env=env,capture_output=True,text=True)
                assert (r.returncode==0)==ok,(r.stdout,r.stderr)
                return r
            cmd(prior)
            share=home/"data/ticklemykeys/desktop-panel";helper=home/".local/bin/tmk-panel"
            old=helper.read_bytes();shell=(share/"quickshell/shell.qml").read_bytes()
            return home,share,helper,old,shell,cmd
        home,share,helper,old,shell,cmd=test_home("upgrade")
        outside=home/"config/waybar/config";outside.parent.mkdir(parents=True);outside.write_text("user config")
        cmd(HERE,"--upgrade-reviewed","--dry-run");assert helper.read_bytes()==old and not (share.parent/"desktop-panel-backups").exists()
        cmd(HERE) if old==(HERE/"tmk-panel").read_bytes() else cmd(HERE,ok=False)
        cmd(HERE,"--upgrade-reviewed")
        assert helper.read_bytes()==(HERE/"tmk-panel").read_bytes()
        assert (share/"quickshell/shell.qml").read_bytes()==(HERE/"quickshell/shell.qml").read_bytes()
        assert outside.read_text()=="user config"
        cmd(HERE,"--upgrade-reviewed") # idempotent
        cmd(HERE,"--rollback-reviewed","--dry-run");assert helper.read_bytes()!=old
        cmd(HERE,"--rollback-reviewed")
        assert helper.read_bytes()==old and (share/"quickshell/shell.qml").read_bytes()==shell
        assert outside.read_text()=="user config"
        cmd(HERE,"--upgrade-reviewed");cmd(HERE,"--rollback-reviewed")
        assert helper.read_bytes()==old
        home,share,helper,old,shell,cmd=test_home("running")
        qs=home/".local/bin/qs";qs.write_text('#!/bin/sh\nprintf "Instance running: %s\\n" "$2"\n');qs.chmod(0o755)
        cmd(HERE,"--upgrade-reviewed",ok=False);assert helper.read_bytes()==old
        qs.write_text('#!/bin/sh\nprintf "No running instances for %s\\n" "$2"\n')
        cmd(HERE,"--upgrade-reviewed");assert helper.read_bytes()!=old
        home,share,helper,old,shell,cmd=test_home("modified")
        user=share/"waybar.css";user.write_bytes(user.read_bytes()+b"\n/* user edit */")
        cmd(HERE,"--upgrade-reviewed",ok=False);assert helper.read_bytes()==old and b"user edit" in user.read_bytes()
        home,share,helper,old,shell,cmd=test_home("linked")
        q=share/"waybar.css";original=q.read_bytes();q.unlink();target=home/"my-style.css";target.write_bytes(original);q.symlink_to(target)
        cmd(HERE,"--upgrade-reviewed",ok=False);assert q.is_symlink() and target.read_bytes()==original and helper.read_bytes()==old

        # Inject failure at second file swap; already-exchanged file must return
        # to its exact former bytes without touching unrelated files.
        loader=importlib.machinery.SourceFileLoader("installer",str(HERE/"install-panel"))
        spec=importlib.util.spec_from_loader(loader.name,loader);mod=importlib.util.module_from_spec(spec);loader.exec_module(mod)
        fault=root/"fault";fault.mkdir();a=fault/"a";b=fault/"b";a.write_bytes(b"old-a");b.write_bytes(b"old-b");a.chmod(0o644);b.chmod(0o644)
        original_exchange=mod.exchange;count=[0]
        def fail_once(x,y):
            count[0]+=1
            if count[0]==2:raise OSError("injected failure")
            return original_exchange(x,y)
        mod.exchange=fail_once
        try:mod.transaction([(a,0o644,b"old-a",b"new-a"),(b,0o644,b"old-b",b"new-b")])
        except OSError:pass
        else:raise AssertionError("Expected injected failure")
        assert a.read_bytes()==b"old-a" and b.read_bytes()==b"old-b"
        print("Exact previous public archive installed, dry-run upgrade, upgrade, idempotence, dry-run rollback, rollback and edit/symlink refusals passed.")
if __name__=="__main__":main()
