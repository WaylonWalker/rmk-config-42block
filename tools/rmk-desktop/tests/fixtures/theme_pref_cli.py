import hashlib,json,os,subprocess,sys,tempfile
from pathlib import Path
bin=Path(sys.argv[1]).resolve()
catalog=Path(__file__).resolve().parents[3]/"shared-themes/catalog.json"
expected=hashlib.sha256(catalog.read_bytes()).hexdigest()
with tempfile.TemporaryDirectory() as td:
 home=Path(td);cfg=home/".config";path=cfg/"ticklemykeys/workbench-theme"
 env={**os.environ,"HOME":td,"XDG_CONFIG_HOME":str(cfg)}
 env.pop("DISPLAY",None);env.pop("WAYLAND_DISPLAY",None)
 def call(*args,code=0):
  result=subprocess.run([str(bin),"--theme-pref",*args],env=env,capture_output=True,text=True,timeout=5)
  assert result.returncode==code,(args,result.returncode,result.stderr,result.stdout)
  d=json.loads(result.stdout)
  assert d["schema"]=="tmk.theme.preference.v1" and d["scope"]=="workbench-local" and d["catalog_sha256"]==expected
  assert d["device_changes"] is False and d["owner_changes"] is False
  return d
 schema=call("schema");assert schema["operations"]==["list","get","set"]
 assert schema["capability_marker"]=="TMK_THEME_FEATURE_V1:"+expected
 assert call("get")["preference"]=={"key":"system","label":"Follow system","state":"default"}
 rows=call("list")["themes"];assert len(rows)==99 and len({r["key"] for r in rows})==99
 assert all("markata" not in r["label"].lower() and "omarchy" not in r["label"].lower() for r in rows)
 assert not cfg.exists()
 assert call("set","2bit-demichrome")["preference"]["key"]=="2bit-demichrome"
 assert path.read_text()=="2bit-demichrome\n" and path.stat().st_mode&0o777==0o600
 ino=path.stat().st_ino;assert call("set","2bit-demichrome")["status"]=="saved";assert path.stat().st_ino!=ino
 assert call("set","markata-light")["preference"]["key"]=="default-light"
 assert call("set","unknown",code=2)["status"]=="refused"
 path.unlink();outside=home/"unrelated";outside.write_text("graphite\n");path.symlink_to(outside)
 assert call("set","paper",code=1)["status"]=="unverified"
 assert outside.read_text()=="graphite\n" and path.is_symlink()
 print("Actual native headless theme helper, catalog and filesystem refusal passed")
