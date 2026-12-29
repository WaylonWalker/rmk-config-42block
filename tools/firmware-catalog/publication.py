"""One-shot firmware release gate. Publication requires the exact reviewed main push."""
from pathlib import Path
import argparse, json, os, re, shutil, subprocess, tempfile, threading
from verify_catalog import REPO, ROOT, need, digest, read_manifest, validate

MARKER="tools/firmware-catalog/release-requests/tmk-firmware-2026.12.28.1.json"
ALLOWED_CHANGES={MARKER,"tools/firmware-catalog/publication.py",".github/workflows/firmware-publish.yml"}
APPROVED_MAIN=os.environ.get("APPROVED_MAIN_REVISION","")
def git(*args):return subprocess.check_output(["git",*args],text=True,timeout=30).strip()
def gh_json(*args):return json.loads(subprocess.check_output(["gh","api",*args],timeout=45))
def marker(m):
    p=Path(MARKER);need(p.is_file(),"missing explicit one-shot release request")
    expected={"schema":1,"release_tag":m["proposed_release_tag"],"approved_main_revision":APPROVED_MAIN,
        "firmware_source_revision":m["source_sha"],"workflow_run_id":m["workflow_run_id"],
        "catalog_source_sha256":digest((ROOT/"catalog-source.json").read_bytes()),
        "release_manifest_sha256":digest(final_manifest(m)),"sha256sums_sha256":digest(expected_sums(m))}
    need(re.fullmatch(r"[a-f0-9]{40}",APPROVED_MAIN) is not None and json.loads(p.read_text())==expected,"exact approved main/catalog/source/run pin")
    return expected
def gate(m):
    event=os.environ.get("GITHUB_EVENT_NAME");ref=os.environ.get("GITHUB_REF")
    if event=="pull_request":
        payload=json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text())
        if payload["pull_request"]["base"]["ref"]!="main":return "none"
        before=payload["pull_request"]["base"]["sha"]; mode="review"
    elif event=="push" and ref=="refs/heads/main":
        payload=json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text())
        before=payload["before"];mode="publish"
    else:return "none"
    if not Path(MARKER).is_file():return "none"
    # A request is effective only at its first introduction.
    old=subprocess.run(["git","cat-file","-e",f"{before}:{MARKER}"],capture_output=True)
    if old.returncode==0:return "none"
    marker(m)
    revision=os.environ.get("GITHUB_SHA")
    need(before==APPROVED_MAIN and git("rev-parse","HEAD")==revision,"exact reviewed main base/head")
    need(set(git("diff","--name-only",before,revision).splitlines())==ALLOWED_CHANGES,"unexpected one-shot changes")
    need(subprocess.run(["git","merge-base","--is-ancestor",m["source_sha"],before]).returncode==0,"firmware source must be an approved main ancestor")
    return mode

def final_manifest(m):
    # These are candidate release URLs in CI, not a live public index.
    # The bytes become public only after verified draft assets exist.
    base=f"https://github.com/{REPO}/releases/download/{m['proposed_release_tag']}"
    out=dict(m,publication_status="published-experimental",release_asset_base=base)
    out["entries"]=[dict(e,download_url=base+"/"+e["uf2"]["asset"]) for e in m["entries"]]
    return (json.dumps(out,indent=2)+"\n").encode()
def assets(m):
    return {e["uf2"]["asset"]:e for e in m["entries"]}
def expected_sums(m):
    rows={n:e["uf2"]["sha256"] for n,e in assets(m).items()}
    rows["manifest.json"]=digest(final_manifest(m))
    return "".join(f"{h}  {n}\n" for n,h in sorted(rows.items())).encode()
def verify_candidate(m,root):
    es=assets(m)
    names=set(es)|{"manifest.json","SHA256SUMS"}
    need({p.name for p in root.iterdir()}==names,"exact eight release assets")
    need(all((root/n).is_file() and not (root/n).is_symlink() for n in names),"regular candidate files")
    for n,e in es.items():
        need((root/n).stat().st_size==e["uf2"]["size_bytes"],"candidate size")
        validate((root/n).read_bytes(),e)
    need((root/"manifest.json").read_bytes()==final_manifest(m),"exact manifest bytes")
    need((root/"SHA256SUMS").read_bytes()==expected_sums(m),"exact checksum sidecar")
    return {n:{"size":(root/n).stat().st_size,"sha256":digest((root/n).read_bytes())} for n in sorted(names)}
def prepare(m,staged,out):
    need(not out.exists(),"fresh output only")
    p=json.loads((staged/"verification.json").read_text())
    need(p["api_verified"] is True and p["publication_disabled"] is True and p["physical_compatibility"]=="unverified" and p["source_revision"]==m["source_sha"] and p["workflow_run_id"]==m["workflow_run_id"] and p["workflow_run_attempt"]==m["workflow_run_attempt"],"actual exact read-only CI proof")
    need(p["artifact_ids"]==sorted(e["artifact"]["id"] for e in m["entries"]) and p["job_ids"]==sorted(e["artifact"]["job_id"] for e in m["entries"]),"exact six jobs/artifacts")
    draft=(json.dumps(dict(m,publication_status="verified-staged-not-published"),indent=2)+"\n").encode()
    need((staged/"manifest.json").read_bytes()==draft and p["asset_sha256"]["manifest.json"]==digest(draft),"exact staged manifest")
    es=assets(m)
    for n,e in es.items():
        need(p["asset_sha256"][n]==e["uf2"]["sha256"] and (staged/n).stat().st_size==e["uf2"]["size_bytes"],"exact prior stage receipt")
        validate((staged/n).read_bytes(),e)
    out.mkdir()
    for n in es:shutil.copyfile(staged/n,out/n)
    (out/"manifest.json").write_bytes(final_manifest(m))
    (out/"SHA256SUMS").write_bytes(expected_sums(m))
    print(json.dumps({"candidate_only":True,"assets":verify_candidate(m,out)},indent=2))
def assert_absent(path):
    r=subprocess.run(["gh","api","--include",path],capture_output=True,text=True,timeout=45)
    need(r.returncode!=0 and re.search(r"(?m)^HTTP/[0-9.]+ 404(?:\s|$)|^gh: .*\(HTTP 404\)$",r.stdout+"\n"+r.stderr) is not None,"cannot confirm absent resource: "+path)
def get_bounded(cmd,expected):
    need(0<expected<=2_000_000,"bounded expected asset size")
    child=subprocess.Popen(cmd,stdout=subprocess.PIPE,stderr=subprocess.DEVNULL)
    expired=threading.Event()
    def abort():
        expired.set();child.kill()
    timer=threading.Timer(90,abort);timer.daemon=True;timer.start()
    data=bytearray()
    try:
        while True:
            q=child.stdout.read1(64*1024)
            if not q:break
            need(len(data)+len(q)<=expected,"asset exceeded verified expected size")
            data.extend(q)
        need(child.wait(timeout=5)==0 and not expired.is_set() and len(data)==expected,"asset download incomplete")
        return bytes(data)
    finally:
        timer.cancel()
        if child.poll() is None:child.kill()
        child.wait();child.stdout.close()
def release_snapshot(api,tag):
    all_releases=subprocess.check_output(["gh","api","--paginate",api+"/releases?per_page=100","--jq",'.[] | [.id,.tag_name] | @tsv'],text=True,timeout=90)
    matches=[line.split("\t",1)[0] for line in all_releases.splitlines() if line.split("\t",1)[-1]==tag]
    need(len(matches)==1 and matches[0].isdigit(),"one exact release, including drafts")
    return gh_json(api+"/releases/"+matches[0])
def check_release(r,tag,expected,draft):
    need(r["tag_name"]==tag and r["draft"] is draft and r["prerelease"] is True,"exact experimental release state")
    aa=r["assets"];need(len(aa)==len(expected) and {a["name"] for a in aa}==set(expected),"exact release asset list")
    for a in aa:
        need(a["state"]=="uploaded" and a["size"]==expected[a["name"]]["size"],"exact release asset size/state")
    return aa
def publish(m,root):
    # The write job cannot be invoked from PR, workflow dispatch or a later main push.
    need(os.environ.get("GITHUB_ACTIONS")=="true" and gate(m)=="publish","not the authorized one-shot main push")
    expected=verify_candidate(m,root);tag=m["proposed_release_tag"];api=f"repos/{REPO}"
    assert_absent(api+"/git/ref/tags/"+tag);assert_absent(api+"/releases/tags/"+tag)
    listing=subprocess.check_output(["gh","api","--paginate",api+"/releases?per_page=100","--jq",'.[].tag_name'],text=True,timeout=90)
    need(tag not in listing.splitlines(),"existing release including draft")
    # Preserve exact original firmware source, not the later workflow commit.
    subprocess.run(["gh","api","--method","POST",api+"/git/refs","-f","ref=refs/tags/"+tag,"-f","sha="+m["source_sha"]],check=True,timeout=45,stdout=subprocess.DEVNULL)
    need(gh_json(api+"/git/ref/tags/"+tag)["object"]["sha"]==m["source_sha"],"exact firmware tag")
    try:
        subprocess.run(["gh","release","create",tag,*[str(root/n) for n in expected],"--repo",REPO,"--verify-tag","--draft","--prerelease","--latest=false","--title","TMK experimental firmware "+m["release_version"],"--notes","Six verified CI UF2 variants. Manual exact model selection only; physical compatibility is not qualified. Preserve a known-good recovery image."],check=True,timeout=180)
        r=release_snapshot(api,tag); aa=check_release(r,tag,expected,True)
        for a in aa:
            e=expected[a["name"]]
            b=get_bounded(["gh","api","-H","Accept: application/octet-stream",api+"/releases/assets/"+str(a["id"])],e["size"])
            need(digest(b)==e["sha256"],"draft asset bytes differ: "+a["name"])
        need(gh_json(api+"/git/ref/tags/"+tag)["object"]["sha"]==m["source_sha"],"tag changed")
        # Publish only after the private draft's actual bytes all match.
        result=gh_json("--method","PATCH",api+"/releases/"+str(r["id"]),"-F","draft=false","-F","prerelease=true")
        check_release(result,tag,expected,False)
        for a in result["assets"]:
            e=expected[a["name"]]
            public=f"https://github.com/{REPO}/releases/download/{tag}/{a['name']}"
            need(a["browser_download_url"]==public,"exact immutable public URL")
            b=get_bounded(["curl","--fail","--location","--silent","--show-error","--proto","=https","--proto-redir","=https","--retry","2","--connect-timeout","10","--max-time","60",public],e["size"])
            need(digest(b)==e["sha256"],"public asset bytes differ: "+a["name"])
        print("Verified public experimental firmware release:",r["html_url"])
    except BaseException:
        print("Publication interrupted: preserve exact tag and any draft/public release for review; no automatic retry, delete, overwrite or site deployment.")
        raise
def main():
    p=argparse.ArgumentParser();s=p.add_subparsers(dest="operation",required=True)
    s.add_parser("gate")
    prepare_args=s.add_parser("prepare");prepare_args.add_argument("--staged",type=Path,required=True);prepare_args.add_argument("--output",type=Path,required=True)
    publish_args=s.add_parser("publish");publish_args.add_argument("--candidate",type=Path,required=True)
    a=p.parse_args(); m=read_manifest()
    if a.operation=="gate":print(gate(m))
    elif a.operation=="prepare":prepare(m,a.staged,a.output)
    else:publish(m,a.candidate)
if __name__=="__main__":main()
