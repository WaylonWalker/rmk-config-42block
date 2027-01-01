#!/usr/bin/env python3
"""Measure read-only panel + two inert producer processes; no physical hardware."""
import json, os, pathlib, subprocess, tempfile, time

HERE=pathlib.Path(__file__).resolve().parent
FAKE='''#!/usr/bin/env python3
import json,sys,time
pid=sys.argv[3] if len(sys.argv)>3 else None
if sys.argv[1]=="--help":
 print("usage: owner {list,telemetry,waybar}")
elif sys.argv[2:]==["--help"]:
 sys.exit(0)
elif sys.argv[1]=="list":
 print(json.dumps({"profiles":[{"profile_id":p,"alias":a,"device":"fixture","owner_identity":"rynk:"+p,"active":True,"configured":True} for p,a in [("default","42block"),("board-0123456789ab","Sam")]],"pinned_profile":"default"}))
else:
 print(json.dumps({"schema":1,"profile_id":pid,"device":"fixture","connected":True,"session_generation":1,"wpm":0,"layer":0,"profile":0}),flush=True)
 while True: time.sleep(60)
'''
def children(pid):
    result=[]
    for path in pathlib.Path("/proc").iterdir():
        if not path.name.isdigit():continue
        try:
            fields=(path/"stat").read_text().rsplit(")",1)[1].split()
            if int(fields[1])==pid:result.append(int(path.name))
        except (OSError,ValueError,IndexError):pass
    return sorted(result)
def stats(pid):
    s=pathlib.Path(f"/proc/{pid}/stat").read_text().rsplit(")",1)[1].split()
    return (int(s[11])+int(s[12])+int(s[13])+int(s[14]),int(s[21])*os.sysconf("SC_PAGE_SIZE"))
def main():
    with tempfile.TemporaryDirectory() as d:
        p=pathlib.Path(d); owner=p/"owner";owner.write_text(FAKE);owner.chmod(0o755)
        env={**os.environ,"TMK_PANEL_OWNER":str(owner),"XDG_CONFIG_HOME":d}
        proc=subprocess.Popen([str(HERE/"tmk-panel"),"watch","--format","json"],env=env,stdout=subprocess.PIPE)
        try:
            for line in proc.stdout:
                s=json.loads(line)
                if len(s["boards"])==2 and all(b["connected"] for b in s["boards"]):break
            time.sleep(.2)
            ids=[proc.pid]+children(proc.pid); assert len(ids)==3, f"Expected 2 mock producers: {ids}"; before={i:stats(i) for i in ids}
            start=time.monotonic();time.sleep(20); elapsed=time.monotonic()-start
            after={i:stats(i) for i in ids}
            hz=os.sysconf("SC_CLK_TCK")
            print(json.dumps({"seconds":round(elapsed,2),"processes":len(ids),"panel_rss_mib":round(after[proc.pid][1]/1048576,2),
              "sum_rss_mib":round(sum(v[1] for v in after.values())/1048576,2),
              "cpu_percent_one_core":round(sum(after[i][0]-before[i][0] for i in ids)/hz/elapsed*100,3)},indent=2))
        finally:proc.terminate();proc.wait(timeout=5);proc.stdout.close()
if __name__=="__main__":main()
