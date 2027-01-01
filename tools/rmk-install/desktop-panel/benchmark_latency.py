#!/usr/bin/env python3
"""Measure local producer->panel NDJSON event latency (no keyboard or HID)."""
import argparse
import json
import os
from pathlib import Path
import selectors
import statistics
import subprocess
import tempfile
import time

HERE = Path(__file__).resolve().parent
OWNER = """#!/usr/bin/env python3
import json,sys,os
profile='default'
if sys.argv[1:]==['--help']:
    print('usage: owner {list,telemetry,waybar,open-pinned}')
elif sys.argv[1:]==['telemetry','--help']:
    pass
elif sys.argv[1:]==['list']:
    print(json.dumps({'profiles':[dict(profile_id=profile,alias='Synthetic',device='fixture',owner_identity='rynk:fixture',configured=True,active=True)],'pinned_profile':profile}))
elif sys.argv[1:]==['telemetry','--profile',profile,'--watch']:
    def emit(w):
        print(json.dumps(dict(schema=1,profile_id=profile,device='fixture',connected=True,session_generation=1,wpm=w,profile=0,layer=2,layer_name='NAV')),flush=True)
    emit(0)
    with open(os.environ['TMK_BENCH_FIFO']) as events:
        for line in events: emit(int(line))
else:
    sys.exit(2)
"""

def benchmark(samples):
    with tempfile.TemporaryDirectory() as d:
        root=Path(d); owner=root/"owner"; fifo=root/"events"
        owner.write_text(OWNER); owner.chmod(0o755); os.mkfifo(fifo,0o600)
        env={**os.environ,"TMK_PANEL_OWNER":str(owner),"TMK_BENCH_FIFO":str(fifo),"XDG_CONFIG_HOME":str(root/"config")}
        proc=subprocess.Popen([str(HERE/"tmk-panel"),"watch","--format","json"],env=env,stdout=subprocess.PIPE)
        sel=selectors.DefaultSelector();sel.register(proc.stdout,selectors.EVENT_READ)
        buf=b"";writer=None
        try:
            def wait(wpm):
                nonlocal buf
                end=time.monotonic()+5
                while time.monotonic()<end:
                    while b"\n" in buf:
                        line,buf=buf.split(b"\n",1)
                        result=json.loads(line)
                        if any(b["connected"] and b.get("wpm")==wpm for b in result["boards"]):
                            return time.monotonic_ns()
                    if sel.select(.1):
                        part=os.read(proc.stdout.fileno(),65536)
                        if not part: raise RuntimeError("panel stream closed")
                        buf+=part
                raise RuntimeError("expected event not observed")
            wait(0)
            end=time.monotonic()+3
            while time.monotonic()<end:
                try:
                    writer=os.open(fifo,os.O_WRONLY|os.O_NONBLOCK)
                    break
                except OSError as exc:
                    if exc.errno != 6: raise
                    time.sleep(.01)
            if writer is None: raise RuntimeError("mock producer did not open FIFO")
            durations=[]
            for value in range(1,samples+1):
                start=time.monotonic_ns()
                os.write(writer,f"{value}\n".encode())
                durations.append((wait(value)-start)/1_000_000)
            result={"schema":1,"scope":"synthetic local FIFO event to panel NDJSON observer",
                    "samples":samples,"median_ms":round(statistics.median(durations),3),
                    "p95_ms":round(sorted(durations)[max(0,(95*samples+99)//100-1)],3),
                    "max_ms":round(max(durations),3),"keyboard_transport_measured":False,
                    "desktop_render_measured":False}
            return result
        finally:
            if writer is not None: os.close(writer)
            proc.terminate();proc.wait(timeout=5)
            sel.close();proc.stdout.close()

if __name__=="__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--samples",type=int,default=30)
    a=parser.parse_args()
    if not 1<=a.samples<=1000: parser.error("samples must be between 1 and 1000")
    print(json.dumps(benchmark(a.samples),indent=2))
