"""Read-only CI manifest/UF2 verification; local staging only, no publication."""
import argparse, json, stat, subprocess, tempfile, threading, zipfile
from pathlib import Path
from firmware_evidence import ROOT, MODELS, REPO, FAMILY, START, END, need, digest, valid_sha, read_manifest, validate

def verify_archive(p,entry,lock_sha):
    need(p.is_file() and p.stat().st_size==entry["artifact"]["zip_size_bytes"]<=2_000_000,"exact bounded archive size")
    raw=p.read_bytes()
    need(digest(raw)==entry["artifact"]["zip_sha256"],f"{entry['id']} ZIP SHA mismatch")
    with zipfile.ZipFile(p) as z:
        expected={entry["uf2"]["member"],"dist/SHA256SUMS","Cargo.lock"}
        infos=z.infolist()
        need(len(infos)==3 and {i.filename for i in infos}==expected,"unexpected/duplicate ZIP members")
        need(all(not i.is_dir() and not stat.S_ISLNK(i.external_attr>>16) and i.file_size<=1_500_000 for i in infos),"unsafe ZIP type/size")
        u=entry["uf2"]; data=z.read(u["member"])
        need(z.read("dist/SHA256SUMS").decode().strip().split()==[u["sha256"],u["member"]],"CI checksum sidecar mismatch")
        need(digest(z.read("Cargo.lock"))==lock_sha,"exact compiled Cargo.lock")
    validate(data,entry)
    return data

def api(path):
    return json.loads(subprocess.check_output(["gh","api",f"repos/{REPO}/{path}"],timeout=45))
def verify_api(m):
    n=m["workflow_run_id"]; rid=m["source_repository_id"]; src=m["source_sha"]
    r=api(f"actions/runs/{n}")
    need(r["id"]==n and r["repository"]["id"]==rid and r["head_repository"]["id"]==rid and r["head_sha"]==src and r["head_branch"]=="main" and r["event"]=="push" and r["status"]=="completed" and r["conclusion"]=="success" and r["path"]==".github/workflows/build.yml" and r["run_attempt"]==m["workflow_run_attempt"],"exact successful main firmware run")
    j=api(f"actions/runs/{n}/attempts/{m['workflow_run_attempt']}/jobs?per_page=100")
    jobs={q["id"]:q for q in j["jobs"]}
    need(j["total_count"]==6 and len(jobs)==6,"exact six jobs")
    a=api(f"actions/runs/{n}/artifacts?per_page=100")
    artifacts={q["id"]:q for q in a["artifacts"]}
    need(a["total_count"]==6 and len(artifacts)==6,"exact six artifacts")
    for e in m["entries"]:
        p=e["artifact"]; job=jobs[p["job_id"]]; artifact=artifacts[p["id"]]; w=artifact["workflow_run"]
        need(job["name"]==p["job_name"] and job["head_sha"]==src and job["status"]=="completed" and job["conclusion"]=="success" and job["run_id"]==n,"exact successful variant job")
        need(artifact["name"]==p["name"] and artifact["size_in_bytes"]==p["zip_size_bytes"] and artifact["expired"] is False and artifact["digest"]=="sha256:"+p["zip_sha256"] and w["id"]==n and w["head_sha"]==src and w["head_branch"]=="main" and w["repository_id"]==rid and w["head_repository_id"]==rid,"exact immutable candidate archive")
    return {"source_revision":src,"workflow_run_id":n,"workflow_run_attempt":m["workflow_run_attempt"],"job_ids":sorted(jobs),"artifact_ids":sorted(artifacts),"api_verified":True}

def fetch_archive(entry,path):
    """Stop a malformed/oversize or hung transfer before it can stage bytes."""
    artifact=entry["artifact"]; aid=artifact["id"]; expected=artifact["zip_size_bytes"]
    need(0<expected<=2_000_000,"bounded exact archive download")
    child=subprocess.Popen(["gh","api",f"repos/{REPO}/actions/artifacts/{aid}/zip"],stdout=subprocess.PIPE,stderr=subprocess.DEVNULL)
    expired=threading.Event()
    def abort():
        expired.set()
        child.kill()
    deadline=threading.Timer(90,abort); deadline.daemon=True; deadline.start()
    received=0
    try:
        with path.open("xb") as out:
            while True:
                data=child.stdout.read1(64*1024)
                if not data: break
                received+=len(data)
                need(received<=expected,"download exceeded exact pinned ZIP size")
                out.write(data)
        need(child.wait(timeout=5)==0 and not expired.is_set() and received==expected,"incomplete/failed artifact download")
    finally:
        deadline.cancel()
        if child.poll() is None: child.kill()
        child.wait()
        child.stdout.close()

def stage(m,inputs,output,api_proof):
    need(not output.exists(),"fresh output only")
    # Verify every archive before creating any staged output.
    files={e["uf2"]["asset"]:verify_archive(inputs/f"{e['id']}.zip",e,m["cargo_lock_sha256"]) for e in m["entries"]}
    output.mkdir()
    for name,data in files.items(): (output/name).write_bytes(data)
    candidate=dict(m, publication_status="verified-staged-not-published")
    manifest=(json.dumps(candidate,indent=2)+"\n").encode()
    (output/"manifest.json").write_bytes(manifest)
    checks={name:digest(data) for name,data in files.items()}; checks["manifest.json"]=digest(manifest)
    (output/"SHA256SUMS").write_text("".join(f"{h}  {name}\n" for name,h in sorted(checks.items())))
    need(all(digest((output/n).read_bytes())==h for n,h in checks.items()),"staged exact digests")
    proof={"publication_disabled":True,"physical_compatibility":"unverified","asset_sha256":checks,**api_proof}
    (output/"verification.json").write_text(json.dumps(proof,indent=2)+"\n")
    print("PASS exact six UF2s and candidate manifest; publication disabled; no device actions")
def main():
    p=argparse.ArgumentParser()
    p.add_argument("--input",type=Path,help="local directory with exact <variant>.zip, no API call")
    p.add_argument("--fetch-ci",action="store_true",help="read-only GitHub API exact run + archives")
    p.add_argument("--output",type=Path,required=True,help="new local staging directory")
    a=p.parse_args(); m=read_manifest()
    need((a.input is not None)!=a.fetch_ci,"select one input mode")
    if a.fetch_ci:
        proof=verify_api(m)
        with tempfile.TemporaryDirectory() as d:
            inp=Path(d)
            for e in m["entries"]:
                fetch_archive(e,inp/f"{e['id']}.zip")
            stage(m,inp,a.output,proof)
    else:
        stage(m,a.input,a.output,{"api_verified":False,"source_revision":m["source_sha"],"workflow_run_id":m["workflow_run_id"]})
if __name__=="__main__": main()
