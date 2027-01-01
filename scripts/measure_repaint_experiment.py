#!/usr/bin/env python3
"""Measured installed GUI process startup and idle usage (offline X11 software rendering)."""
import json, os, pathlib, re, signal, statistics, subprocess, time
root=pathlib.Path(os.environ["RUNNER_TEMP"])/"tmk-repaint-study"
proc=pathlib.Path("/proc")
hz=os.sysconf("SC_CLK_TCK")
def shell(*args, **kw):
    return subprocess.check_output(args, text=True, timeout=3, stderr=subprocess.DEVNULL, **kw)
def snapshot():
    rows={}
    for p in proc.iterdir():
        if not p.name.isdecimal(): continue
        try:
            x=(p/"stat").read_text().rsplit(")",1)[1].split()
            rows[int(p.name)]={"parent":int(x[1]),"ticks":int(x[11])+int(x[12]),"start":int(x[19])}
        except (OSError,IndexError,ValueError): pass
    return rows
def family(pid):
    rows=snapshot()
    ids={pid}
    while True:
        new=ids|{k for k,v in rows.items() if v["parent"] in ids}
        if new==ids: break
        ids=new
    return {k:v for k,v in rows.items() if k in ids}
def measure(pid):
    rows=family(pid)
    if pid not in rows: raise RuntimeError("GUI disappeared")
    rss=pss=0
    for k,v in rows.items():
        try:
            lines=(proc/str(k)/"smaps_rollup").read_text()
            rss+=int(re.search(r"^Rss:\s+(\d+) kB",lines,re.M)[1])
            pss+=int(re.search(r"^Pss:\s+(\d+) kB",lines,re.M)[1])
        except FileNotFoundError: pass
        except ProcessLookupError: pass
    return {"t":time.monotonic(),"rss_mib":rss/1024,"pss_mib":pss/1024,
            "process_count":len(rows),"rows":rows}
def mapped(pid):
    candidates=re.findall(r"^\s+(0x[0-9a-f]+)\s",shell("xwininfo","-root","-children"),re.M)
    ids=family(pid)
    for w in candidates:
        try:
            prop=shell("xprop","-id",w,"_NET_WM_PID")
            m=re.search(r"=\s*(\d+)\s*$",prop)
            if not m or int(m[1]) not in ids:continue
            info=shell("xwininfo","-id",w)
            if "Map State: IsViewable" in info and re.search(r"Width: (?:[5-9]\d\d|\d{4,})\b",info):return w
        except subprocess.SubprocessError: pass
    return None
def trial(label,n):
    base=root/label
    env=os.environ.copy()
    env.update(HOME=str(base/"home"),XDG_DATA_HOME=str(base/"data"),XDG_CONFIG_HOME=str(base/"config"),
        XDG_RUNTIME_DIR=str(base/"run"),LIBGL_ALWAYS_SOFTWARE="1",XDG_SESSION_TYPE="x11",
        DBUS_SESSION_BUS_ADDRESS="unix:path="+str(base/"no-dbus"),DBUS_SYSTEM_BUS_ADDRESS="unix:path="+str(base/"no-system-dbus"))
    env.pop("WAYLAND_DISPLAY",None)
    launcher=root/"binaries"/label
    backend=root/"backend"/"tmk-workbench-beta-b7bfc3415365"/"rmk-status"
    log=root/f"{label}-{n}.log"
    with log.open("wb") as f:
        start=time.monotonic()
        p=subprocess.Popen([str(launcher),"--backend",str(backend)],env=env,stdout=f,stderr=f,start_new_session=True)
        try:
            w=None
            while time.monotonic()-start<25:
                if p.poll() is not None: raise RuntimeError("GUI exited before map")
                w=mapped(p.pid)
                if w:break
                time.sleep(.025)
            if not w: raise RuntimeError("No mapped GUI window")
            startup=(time.monotonic()-start)*1000
            time.sleep(3)
            if n==1:
                subprocess.run(["import","-window",w,str(root/f"{label}-actual.png")],timeout=5,check=True)
            readings=[measure(p.pid)]
            for _ in range(10):
                time.sleep(1);readings.append(measure(p.pid))
            ticks=0
            for a,b in zip(readings,readings[1:]):
                for k,v in b["rows"].items():
                    old=a["rows"].get(k)
                    if old and old["start"]==v["start"]: ticks+=max(0,v["ticks"]-old["ticks"])
            elapsed=readings[-1]["t"]-readings[0]["t"]
            return {"startup_window_ms":round(startup,2),"rss_mib_median":round(statistics.median(x["rss_mib"] for x in readings),3),
                "pss_mib_median":round(statistics.median(x["pss_mib"] for x in readings),3),
                "cpu_percent_one_core_observed_processes":round(100*ticks/hz/elapsed,4),
                "idle_seconds":round(elapsed,3),"process_count_min":min(x["process_count"] for x in readings),
                "process_count_max":max(x["process_count"] for x in readings),"cpu_ticks":ticks}
        finally:
            try:os.killpg(p.pid,signal.SIGTERM)
            except ProcessLookupError:pass
            try:p.wait(timeout=4)
            except subprocess.TimeoutExpired:os.killpg(p.pid,signal.SIGKILL);p.wait()
def main():
    results={"schema":1,"scope":"direct same-source compiled Linux GUI offline; Xvfb X11 1280x900 24-bit; Mesa software GL; process launch to first viewable X11 window, not paint or usability; 3s settle then 11 process tree samples at 1s intervals; no HID/BLE and no live devices; CPU excludes observed process exits between samples, Xvfb/driver outside app process tree; shared system disk cache not flushed",
        "baseline_source":"b7bfc341536534b39cb3c6bdeaca7bc186243cdc",
        "shared_backend_bundle_sha256":"59a88b084a71469bc6861f4a88ba5352875ed7935eb42f45a569cd40a78f978d",
        "build_receipts":(root/"build-receipts.txt").read_text(),
        "workflow_source":os.environ["GITHUB_SHA"],"workflow_run":os.environ["GITHUB_RUN_ID"],
        "kernel":os.uname().release,"cpu_model":next(l.split(":",1)[1].strip() for l in (proc/"cpuinfo").read_text().splitlines() if l.startswith("model name")),
        "renderer":shell("glxinfo","-B"),"clock_ticks_per_second":hz,"samples":{"baseline":[],"candidate":[]}}
    for n in range(1,6):
        for label in (("baseline","candidate") if n%2 else ("candidate","baseline")):
            r=trial(label,n); results["samples"][label].append(r);print(label,n,r,flush=True)
    results["summary"]={label:{k:statistics.median(x[k] for x in vals) for k in ("startup_window_ms","rss_mib_median","pss_mib_median","cpu_percent_one_core_observed_processes")} for label,vals in results["samples"].items()}
    (root/"gui-performance.json").write_text(json.dumps(results,indent=2)+"\n")
    print(json.dumps(results["summary"],indent=2))
if __name__=="__main__":main()
