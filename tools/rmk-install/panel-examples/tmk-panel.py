#!/usr/bin/env python3
"""Read-only status formatter example. No desktop config installation."""
import argparse,html,json,pathlib,re,subprocess

def format_status(s,kind,tmk,profile):
    live=isinstance(s,dict)and type(s.get("schema"))is int and s.get("schema")==1 and s.get("profile_id")==profile and s.get("connected")is True
    if not live:
        label="TMK offline";detail="Selected board unavailable"
    else:
        def num(k):return s[k]if type(s.get(k))is int and s[k]>=0 else None
        layer=s.get("layer_name")
        if not isinstance(layer,str)or not re.fullmatch(r"[A-Za-z0-9 _-]{1,32}",layer):layer=f"L{num('layer')}"if num("layer")is not None else"Layer —"
        label=f"TMK {layer} · "+(str(num("wpm"))if num("wpm")is not None else "—")+" WPM"
        detail=(f"BT{num('profile')}"if num("profile")is not None else"BLE —")+" · "+(f"{num('battery_percent')}%"if num("battery_percent")is not None else"battery —")
    if kind=="waybar":
        return json.dumps({"text":html.escape(label),"tooltip":html.escape(detail),"class":"connected"if live else"disconnected"})
    if kind=="yasb":return json.dumps({"text":label,"detail":detail})
    if kind=="text":return label+" · "+detail
    # Click actions only from fixed, validated local arguments. No device
    # label, error message, or remote data ever enters command attributes.
    line=[label,"---",detail]
    if re.fullmatch(r"/[A-Za-z0-9_./-]+",tmk)and re.fullmatch(r"default|board-[0-9a-f]{12}",profile):
        if kind=="swiftbar":line.append(f"Open TMK | bash={tmk} param1=gui param2=--profile param3={profile} terminal=false")
        else:line.append(f'Open TMK | bash="{tmk} gui --profile {profile}" terminal=false')
    return "\n".join(line)

def main():
    p=argparse.ArgumentParser();p.add_argument("--tmk",required=True);p.add_argument("--profile",required=True);p.add_argument("--format",required=True,choices=("waybar","yasb","swiftbar","argos","kargos","text"));a=p.parse_args()
    if not pathlib.Path(a.tmk).is_absolute()or not re.fullmatch(r"default|board-[0-9a-f]{12}",a.profile):p.error("Enter exact local absolute CLI path and profile ID")
    try:
        r=subprocess.run([a.tmk,"status","--json","--profile",a.profile],capture_output=True,timeout=8,check=True)
        if len(r.stdout)>65536:raise ValueError("Oversized status")
        s=json.loads(r.stdout)
        if not isinstance(s,dict):raise ValueError("Malformed status")
    except (OSError,ValueError,subprocess.SubprocessError):s={}
    print(format_status(s,a.format,a.tmk,a.profile))
if __name__=="__main__":main()
