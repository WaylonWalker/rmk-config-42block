#!/usr/bin/env python3
"""Standalone source-only TMK factory frontend (not included in public beta)."""
import argparse
import json
import pathlib
import subprocess
import sys
import tmk_factory as project
import tmk_factory_build as compiler

TEMPLATE=pathlib.Path(__file__).resolve().parent/"template"
RUST="1.101.0"; HOST="x86_64-unknown-linux-gnu"; FLIP="0.1.12"
SCHEMA="tmk.factory-progress.v1"

class Progress:
    def __init__(self,path):
        self.stream=pathlib.Path(path).open("x",encoding="ascii") if path else None
        self.sequence=0
        self.recipe=None
        self.terminal=False
    def emit(self,stage,**fields):
        if self.terminal:return
        if "recipe_sha256" in fields:
            self.recipe=fields.pop("recipe_sha256")
        self.sequence+=1
        event={"schema":SCHEMA,"sequence":self.sequence,"stage":stage,"source_sha":project.SOURCE,
               "recipe_sha256":self.recipe,"flash_authority":False,**fields}
        if self.stream:
            self.stream.write(project.canonical(event).decode()+"\n")
            self.stream.flush()
        self.terminal=stage in ("ready_source_only","ready_project_only","held","cancelled")
    def close(self):
        if self.stream:self.stream.close()

def tools(parser,cache=False):
    parser.add_argument("--rust-version",default=RUST,help="exact preinstalled compiler version (default qualified)")
    parser.add_argument("--host",default=HOST,help="compiler host (only Linux x86_64 qualified)")
    parser.add_argument("--flip-link-version",default=FLIP,help="exact preinstalled linker version")
    if cache:
        parser.add_argument("--cache",required=True,help="explicit local private Cargo dependency and target cache")
        parser.add_argument("--offline",action="store_true",help="refuse network dependency downloads")

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--progress-file",help="new NDJSON file, separate from technical compiler stderr")
    s=p.add_subparsers(dest="command",required=True)
    n=s.add_parser("template",help="verify exact public source template and dependency lock receipt");n.add_argument("--source",default=str(TEMPLATE))
    n=s.add_parser("new",help="create an editable sealed project draft");n.add_argument("output")
    n=s.add_parser("seal",help="seal an edited recipe body");n.add_argument("input");n.add_argument("output")
    n=s.add_parser("validate",help="validate sealed recipe metadata");n.add_argument("project");n.add_argument("--complete",action="store_true")
    n=s.add_parser("inspect",help="read a private sealed recovery recipe (contains keymap)");n.add_argument("project")
    n=s.add_parser("stage",help="generate verified local source only");n.add_argument("project");n.add_argument("--source",default=str(TEMPLATE),help="verified packaged template by default; explicit exact checkout optional");n.add_argument("--output",required=True)
    n=s.add_parser("prepare",help="stage and compile a complete recipe in one local command");n.add_argument("project");n.add_argument("--source",default=str(TEMPLATE),help="verified packaged template by default; explicit exact checkout optional");n.add_argument("--output",required=True);tools(n,True)
    n=s.add_parser("plan",help="show exact local build plan");n.add_argument("source");tools(n)
    n=s.add_parser("build",help="compile verified staged source");n.add_argument("source");tools(n,True)
    n=s.add_parser("doctor",help="check installed exact build tools without installing anything");tools(n)
    a=p.parse_args()
    progress=None
    try:
        progress=Progress(a.progress_file)
        if a.command in ("new","seal"):
            progress.emit("validating_project")
            body=project.draft() if a.command=="new" else project.read(a.input)
            value=project.seal(body)
            project.write_new(a.output,value)
            progress.emit("ready_project_only",recipe_sha256=value["sha256"])
            result={"project_sha256":value["sha256"],"status":"saved-local-draft","flash_authority":False}
        elif a.command=="template":
            progress.emit("validating_source")
            result=project.template_receipt(a.source)
            progress.emit("ready_source_only")
        elif a.command in ("validate","inspect"):
            progress.emit("validating_project")
            body=project.open_project(project.read(a.project))
            complete=a.command=="inspect" or a.complete
            project.validate(body,complete)
            progress.emit("ready_project_only",recipe_sha256=project.digest(body))
            result={"project_sha256":project.digest(body),"status":"validated","complete_requested":complete,"flash_authority":False}
            if a.command=="inspect":result["body"]=body
        elif a.command in ("stage","prepare"):
            progress.emit("validating_project")
            body=project.open_project(project.read(a.project))
            project.validate(body,True)
            progress.emit("preparing_source",recipe_sha256=project.digest(body))
            receipt=project.stage(body,a.source,a.output)
            progress.emit("source_prepared")
            if a.command=="stage":
                progress.emit("ready_source_only")
                result=receipt
            else:
                result=compiler.compile_source(a.output,a.cache,a.rust_version,a.host,a.flip_link_version,progress.emit,offline=a.offline)
        elif a.command=="doctor":
            progress.emit("checking_toolchain")
            actual=compiler.actual_tools(a.rust_version,a.host,a.flip_link_version)
            _,verifier=compiler.actual_payload_tool(a.rust_version,a.host)
            progress.emit("ready_source_only")
            result={"status":"toolchain-present","actual_tools":actual,"payload_verifier":verifier,"flash_authority":False}
        elif a.command=="plan":
            progress.emit("validating_source")
            result=compiler.plan(a.source,a.rust_version,a.host,a.flip_link_version)
            progress.emit("ready_source_only",recipe_sha256=result["inputs"]["project_sha256"])
        else:
            result=compiler.compile_source(a.source,a.cache,a.rust_version,a.host,a.flip_link_version,progress.emit,offline=a.offline)
        print(project.canonical(result).decode())
        return 0
    except KeyboardInterrupt:
        if progress:progress.emit("cancelled",reason="user_interrupt")
        print("Cancelled. No firmware transfer was started.",file=sys.stderr)
        return 130
    except (ValueError,OSError,KeyError,TypeError,OverflowError,subprocess.CalledProcessError) as e:
        if progress:progress.emit("held",reason="validation_or_build_failed")
        print(f"HOLD: {e}",file=sys.stderr)
        return 2
    finally:
        if progress:progress.close()

if __name__=="__main__":
    raise SystemExit(main())
