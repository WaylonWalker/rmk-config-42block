#!/usr/bin/env python3
"""Native SNI proof with an isolated D-Bus session and a synthetic read-only panel.
No real keyboard, desktop service, HID, Bluetooth or owner is accessed.
"""
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time

import dbus
import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

WATCHER = "org.kde.StatusNotifierWatcher"
ITEM = "org.kde.StatusNotifierItem"
PROPS = "org.freedesktop.DBus.Properties"
MENU = "com.canonical.dbusmenu"

class Watcher(dbus.service.Object):
    def __init__(self, bus, path):
        self.name = dbus.service.BusName(WATCHER, bus=bus)
        super().__init__(self.name, "/StatusNotifierWatcher")
        self.path = Path(path)
        self.items = []

    @dbus.service.method(WATCHER, in_signature="s", out_signature="", sender_keyword="sender")
    def RegisterStatusNotifierItem(self, service, sender=None):
        service = str(service)
        item = (str(sender), service) if service.startswith("/") else (service, "/StatusNotifierItem")
        self.items.append(item)
        self.path.write_text(json.dumps(self.items))

    @dbus.service.method(PROPS, in_signature="ss", out_signature="v")
    def Get(self, interface, prop):
        if str(interface) != WATCHER:
            raise dbus.exceptions.DBusException("Unknown interface")
        return self.props()[str(prop)]

    @dbus.service.method(PROPS, in_signature="s", out_signature="a{sv}")
    def GetAll(self, interface):
        return self.props() if str(interface) == WATCHER else {}

    def props(self):
        return {"IsStatusNotifierHostRegistered": dbus.Boolean(True),
                "ProtocolVersion": dbus.Int32(0),
                "RegisteredStatusNotifierItems": dbus.Array([a+b for a,b in self.items], signature="s")}

HELPER = """#!/usr/bin/python3
import json,os,sys, pathlib
root=pathlib.Path(os.environ['TMK_SNI_FIXTURE'])
with (root/'calls.jsonl').open('a') as f:
    f.write(json.dumps({'pid':os.getpid(),'args':sys.argv[1:]})+'\\n')
if sys.argv[1:]==['watch','--format','json']:
    with (root/'fifo').open() as source:
        for line in source:
            print(line.rstrip('\\n'),flush=True)
elif sys.argv[1:] in [['select','default'],['select','board-0123456789ab'],['open','--profile','default'],['open','--profile','board-0123456789ab'],['next'],['previous']]:
    pass
else:
    sys.exit('Unknown synthetic helper command')
"""

def wait_for(fn, timeout=8):
    end=time.monotonic()+timeout
    last=None
    while time.monotonic()<end:
        try:
            result=fn()
            if result:
                return result
        except (dbus.DBusException, OSError, ValueError) as exc:
            last=str(exc)
        time.sleep(.05)
    raise AssertionError(f"Timed out waiting for native D-Bus state: {last}")

def read_calls(root):
    p=root/'calls.jsonl'
    return [json.loads(s) for s in p.read_text().splitlines()] if p.exists() else []

def calls_include(root, args):
    return any(c['args']==args for c in read_calls(root))

def send_frame(fd, frame):
    os.write(fd, json.dumps(frame).encode() + b'\n')

def menu_labels(layout):
    result={}
    def scan(node):
        ident, props, children = node
        if 'label' in props:
            result[str(props['label'])]=int(ident)
        for child in children: scan(child)
    scan(layout)
    return result

def verify(binary):
    with tempfile.TemporaryDirectory(prefix="tmk-sni-proof-") as d:
        root=Path(d)
        home=root/'home'; (home/'.local/bin').mkdir(parents=True)
        runtime=root/'runtime';runtime.mkdir(mode=0o700)
        helper=home/'.local/bin/tmk-panel';helper.write_text(HELPER);helper.chmod(0o700)
        os.mkfifo(root/'fifo',0o600)
        env=os.environ | {'HOME':str(home),'XDG_RUNTIME_DIR':str(runtime),'TMK_SNI_FIXTURE':str(root)}
        watcher=subprocess.Popen([sys.executable,__file__,'watcher',str(root/'registered.json')], env=env)
        app=None; fd=None
        try:
            bus=dbus.SessionBus()
            wait_for(lambda:bus.name_has_owner(WATCHER))
            app=subprocess.Popen([binary],env=env,stdout=subprocess.PIPE,stderr=subprocess.PIPE)
            def registered():
                p=root/'registered.json'
                return json.loads(p.read_text()) if p.exists() else None
            registrations=wait_for(registered)
            assert len(registrations)==1,registrations
            service,path=registrations[0]
            obj=bus.get_object(service,path)
            props=dbus.Interface(obj,PROPS)
            tray=dbus.Interface(obj,ITEM)
            fd=wait_for(lambda:os.open(root/'fifo',os.O_WRONLY|os.O_NONBLOCK))
            first={'schema':1,'available':True,'mode':'structured','selected':'default','boards':[
                {'id':'default','name':'Fixture <&_','connected':True,'session_generation':1,'layer_name':'NAV','profile':1,'bt_name':'Desk','wpm':42,'battery_percent':78,'transport':'ble'},
                {'id':'board-0123456789ab','name':'Second','connected':True,'session_generation':2,'layer_name':'BASE','profile':0,'wpm':17,'transport':'usb'}]}
            send_frame(fd,first)
            wait_for(lambda:'2 connected / 2 enrolled' in str(props.Get(ITEM,'Title')))
            tooltip=wait_for(lambda: (t if '42 WPM' in str(t) and '17 WPM' in str(t) else None) if (t:=props.Get(ITEM,'ToolTip')) else None)
            assert '&lt;&amp;' in str(tooltip),tooltip
            menu_path=str(props.Get(ITEM,'Menu'))
            menu=dbus.Interface(bus.get_object(service,menu_path),MENU)
            labels=menu_labels(menu.GetLayout(0,-1,dbus.Array([],signature='s'))[1])
            assert any('Second' in x for x in labels) and 'Open Workbench' in labels,labels
            assert not any('Set layer' in x or 'Switch BT' in x or 'density' in x.lower() for x in labels)
            selected=next(i for k,i in labels.items() if 'Second' in k)
            menu.Event(dbus.Int32(selected),'clicked',dbus.String('',variant_level=1),dbus.UInt32(0))
            wait_for(lambda:calls_include(root,['select','board-0123456789ab']))
            # Selection is owner-feed driven; the synthetic helper never writes device state.
            first['selected']='board-0123456789ab'
            send_frame(fd,first)
            wait_for(lambda:'✓ Second' in str(menu.GetLayout(0,-1,dbus.Array([],signature='s'))))
            menu.Event(dbus.Int32(labels['Open Workbench']),'clicked',dbus.String('',variant_level=1),dbus.UInt32(0))
            wait_for(lambda:calls_include(root,['open','--profile','board-0123456789ab']))
            dup=subprocess.run([binary],env=env,capture_output=True,timeout=5)
            assert dup.returncode!=0 and b'already running' in dup.stderr,dup.stderr
            # Sender marks board offline while intentionally retaining stale values.
            first['boards'][0]['connected']=False
            send_frame(fd,first)
            wait_for(lambda:'1 connected / 2 enrolled' in str(props.Get(ITEM,'Title')))
            assert '42 WPM' not in str(props.Get(ITEM,'ToolTip'))
            # Malformed duplicate identity clears state, never guesses which is live.
            first['boards'][1]['id']='default'
            send_frame(fd,first)
            wait_for(lambda:'0 connected / 0 enrolled' in str(props.Get(ITEM,'Title')))
            assert '17 WPM' not in str(props.Get(ITEM,'ToolTip'))
            os.close(fd);fd=None
            assert len(wait_for(registered))==1
            app.send_signal(signal.SIGTERM)
            out,err=app.communicate(timeout=8)
            assert app.returncode==0,(out,err)
            watchers=[c['pid'] for c in read_calls(root) if c['args']==['watch','--format','json']]
            assert watchers and not any(Path(f'/proc/{pid}').exists() for pid in watchers),watchers
            print(json.dumps({'schema':'tmk.sni-fixture.v1','registered':1,'boards':2,'menu_selection_verified':True,'exact_open_verified':True,
                'duplicate_refused':True,'stale_cleared':True,'malformed_cleared':True,'graceful_teardown':True,'hardware_access':False,
                'argv': [c['args'] for c in read_calls(root)]}, sort_keys=True))
        finally:
            if fd is not None: os.close(fd)
            if app is not None and app.poll() is None:
                app.send_signal(signal.SIGTERM)
                try: app.wait(timeout=8)
                except subprocess.TimeoutExpired: app.kill(); app.wait()
            watcher.terminate();watcher.wait(timeout=5)

if __name__=='__main__':
    if sys.argv[1]=='watcher':
        DBusGMainLoop(set_as_default=True)
        watcher=Watcher(dbus.SessionBus(),sys.argv[2])
        GLib.MainLoop().run()
    else:
        verify(str(Path(sys.argv[1]).resolve(strict=True)))
