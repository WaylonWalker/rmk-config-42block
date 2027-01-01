#!/usr/bin/env python3
"""Real headless Sway Wayland workspace regression; exclusively synthetic owner.
Not a physical Hyprland/NVIDIA or ANR-ping qualification.
"""
import hashlib,json,os,pathlib,re,shutil,signal,subprocess,sys,tempfile,time

P=pathlib.Path(__file__).resolve().parent.parent
APP_ID="com.ticklemykeys.rmk"
BINARY=pathlib.Path(sys.argv[1]).resolve()
OUT=pathlib.Path(sys.argv[2]).resolve()
OUT.mkdir(parents=True,exist_ok=True)

def wait_for(fn,seconds=12,why="condition"):
    deadline=time.monotonic()+seconds
    while time.monotonic()<deadline:
        value=fn()
        if value:return value
        time.sleep(.05)
    raise AssertionError("Timed out: "+why)
def stop(child):
    if child is not None and child.poll() is None:
        try:os.killpg(child.pid,signal.SIGTERM)
        except ProcessLookupError:return
        try:child.wait(3)
        except subprocess.TimeoutExpired:os.killpg(child.pid,signal.SIGKILL);child.wait(3)
def write_exec(path,content):
    path.write_text(content);path.chmod(0o700)

def main():
    with tempfile.TemporaryDirectory(prefix="tmk-wayland-") as root:
        root=pathlib.Path(root)
        runtime=root/"runtime";home=root/"home";config=root/"config";state=root/"state";bundle=root/"bundle"
        for p in (runtime,home,config,state,bundle):p.mkdir(mode=0o700)
        env=os.environ.copy()
        for key in ("DISPLAY","WAYLAND_DISPLAY","WAYLAND_SOCKET","SWAYSOCK","XDG_SESSION_TYPE"):env.pop(key,None)
        env.update(HOME=str(home),XDG_RUNTIME_DIR=str(runtime),XDG_CONFIG_HOME=str(config),XDG_STATE_HOME=str(state),
                   WLR_BACKENDS="headless",WLR_RENDERER="pixman",WLR_LIBINPUT_NO_DEVICES="1",WLR_HEADLESS_OUTPUTS="1",
                   LIBGL_ALWAYS_SOFTWARE="1",XDG_CURRENT_DESKTOP="sway",XDG_SESSION_TYPE="wayland")
        cfg=root/"sway.conf";cfg.write_text("xwayland disable\noutput HEADLESS-1 resolution 1120x800\nfocus_follows_mouse no\nworkspace 1\n")
        log=OUT/"sway.log";debug=OUT/"wayland-client.log";backend_log=OUT/"synthetic-backend.log"
        sway=app=None
        try:
            with log.open("wb") as f:
                sway=subprocess.Popen(["sway","-d","-c",str(cfg)],env=env,stdout=f,stderr=f,start_new_session=True)
            ipc=wait_for(lambda:next(iter(runtime.glob("sway-ipc.*.sock")),None),why="Sway IPC socket")
            display=wait_for(lambda:next((p for p in runtime.glob("wayland-*") if p.is_socket()),None),why="Wayland socket")
            env.pop("WLR_BACKENDS",None);env.pop("WLR_RENDERER",None)
            env.update(SWAYSOCK=str(ipc),WAYLAND_DISPLAY=display.name,WAYLAND_DEBUG="client")
            def msg(*args):
                r=subprocess.run(["swaymsg","-r","-s",str(ipc),*args],env=env,capture_output=True,text=True,timeout=4,check=True)
                return json.loads(r.stdout)
            def command(cmd):
                a=msg(cmd);assert all(v.get("success") for v in a),a
            # Socket creation precedes compositor readiness on newer Sway.
            # Require actual valid IPC response before the app is launched.
            def ipc_ready():
                try:return {"outputs":msg("-t","get_outputs")}
                except (subprocess.CalledProcessError,subprocess.TimeoutExpired,json.JSONDecodeError):return None
            ready=wait_for(ipc_ready,seconds=12,why="Sway valid IPC readiness")
            if not ready["outputs"]:command("create_output")
            command("workspace 1")
            serial="rynk:fixture-shortblock";product="fixture-shortblock"
            socket=runtime/"tmk-rmk"/"status.sock";socket.parent.mkdir()
            row=dict(configured=True,profile_id="default",device=product,owner_identity=serial,
                     alias="Synthetic BLE owner",service_available=True,active=True,enabled=True,socket=str(socket),error=None)
            registry=dict(profiles=[row],default_profile="default",pinned_profile="default",service_available=True,error=None)
            write_exec(bundle/"tmk-rmk-owner","#!/usr/bin/env python3\nimport sys,json\na=sys.argv[1:]\n"
                +"if a==['list']: print("+repr(json.dumps(registry))+")\n"
                +"elif a in [['status','--profile','default'],['status']]: print("+repr(json.dumps(row))+")\n"
                +"else: raise SystemExit('Forbidden synthetic helper action')\n")
            status=dict(connected=True,device=product,transport="ble",owner_identity=serial,session_generation=1,
                        layer=0,layer_name="Base",battery_percent=80,wpm=0,sleeping=False,profile=0,error=None)
            reply=dict(status,layout={"default_variant":0,"variants":[{"name":"synthetic two keys","keys":[
                {"row":0,"col":0,"rect":{"x":0,"y":0,"w":1,"h":1}},{"row":0,"col":1,"rect":{"x":1,"y":0,"w":1,"h":1}}]}]},
                keymap={"rows":1,"cols":2,"layers":2,"labels":["A","B","Left","Right"],"layer_names":["Base","Nav"]},
                lock={"locked":True,"unlocking":False})
            write_exec(bundle/"rmk-status","#!/usr/bin/env python3\nimport sys,json,time\na=sys.argv[1:]\n"
                +"assert a[:2]==['--socket',"+repr(str(socket))+"] and a[2:] in [['--watch'],['--layout']]\n"
                +"with open("+repr(str(backend_log))+",'a') as f: f.write(a[-1]+'\\n')\n"
                +"if a[-1]=='--layout': print("+repr(json.dumps(reply))+")\n"
                +"else:\n s="+repr(status)+"\n for n in range(1600):\n  s['wpm']=n%90; s['layer']=n%2; print(json.dumps(s),flush=True); time.sleep(.05)\n")
            shutil.copy2(BINARY,bundle/"rmk-desktop")
            shutil.copy2(P/"standalone-beta/start-workbench.sh",bundle/"start-workbench.sh")
            files=["rmk-status","rmk-desktop","tmk-rmk-owner","start-workbench.sh"]
            (bundle/"SHA256SUMS").write_text("".join(hashlib.sha256((bundle/name).read_bytes()).hexdigest()+"  "+name+"\n" for name in files))
            with debug.open("wb") as f:app=subprocess.Popen(["bash",str(bundle/"start-workbench.sh")],env=env,stdout=f,stderr=f,start_new_session=True)
            def read_log():return debug.read_text(errors="replace")
            def node():
                def walk(n):
                    if n.get("app_id")==APP_ID:return n
                    for child in n.get("nodes",[])+n.get("floating_nodes",[]):
                        if found:=walk(child):return found
                return walk(msg("-t","get_tree"))
            wait_for(node,why="native Wayland app_id")
            wait_for(lambda:backend_log.exists() and "--layout" in backend_log.read_text(),why="verified synthetic BLE layout fixture")
            wait_for(lambda:"xdg_surface" in read_log() and "ack_configure" in read_log(),why="initial configure ack")
            text=read_log();assert ("set_app_id(\""+APP_ID+"\"") in text
            assert "native Wayland nonblocking swap interval" in text
            # Repeatedly hide the live, telemetry-updating window and return.
            # Every return must produce a fresh client configure acknowledgement.
            cycles=[]
            for cycle in range(6):
                command("workspace 2")
                time.sleep(2.2)
                assert app.poll() is None,"Workbench exited while hidden"
                before=read_log().count(".ack_configure(")
                start=time.monotonic();command("workspace 1")
                command('[app_id="'+APP_ID+'"] focus')
                wait_for(lambda:read_log().count(".ack_configure(")>before,seconds=3,why="client ack after hidden workspace")
                cycles.append(round((time.monotonic()-start)*1000))
                assert node() and app.poll() is None
            # A fresh real compositor close request must return, not hang.
            start=time.monotonic();command('[app_id="'+APP_ID+'"] kill')
            app.wait(timeout=4)
            receipt={"compositor":"Sway headless / software renderer","native_wayland":True,"fixture":"synthetic enrolled BLE status+layout",
                     "hidden_cycles":len(cycles),"return_ack_ms":cycles,"close_ms":round((time.monotonic()-start)*1000),
                     "ping_pong_count":{"ping":len(re.findall(r"xdg_wm_base[^\n]*\.ping\(",read_log())),"pong":len(re.findall(r"xdg_wm_base[^\n]*\.pong\(",read_log()))},
                     "scope":"Wayland workspace smoke; not Hyprland/NVIDIA physical ANR evidence"}
            assert app.returncode==0,app.returncode
            (OUT/"receipt.json").write_text(json.dumps(receipt,indent=2)+"\n");print(json.dumps(receipt))
        finally:
            stop(app);stop(sway)

if __name__=="__main__":main()
