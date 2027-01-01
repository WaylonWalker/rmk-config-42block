#!/usr/bin/env python3
"""Cooperative handoff tests: fake exact owner/USB/systemd/child; no device writes."""
import contextlib
import importlib.machinery
import importlib.util
import io
import json
import os
from pathlib import Path
import stat
import subprocess
import sys
import tempfile
import unittest
from types import SimpleNamespace
from unittest.mock import patch, MagicMock, call

ROOT=Path(__file__).resolve().parent
loader=importlib.machinery.SourceFileLoader("owner",str(ROOT/"tmk-rmk-owner"))
spec=importlib.util.spec_from_loader(loader.name,loader)
owner=importlib.util.module_from_spec(spec);loader.exec_module(owner)
PRODUCT="shortblock";SERIAL="rynk:fixture123";PROFILE="board-123456789abc";GEN=7
CFG={"device":PRODUCT,"owner_identity":SERIAL,"ble_id":'{"id":"test"}',"alias":"Short"}
STAMP=(9,11,13);PID=1234;TOKEN="1234:9:11:13:7"
STATUS={"connected":True,"device":PRODUCT,"transport":"usb","owner_identity":SERIAL,"session_generation":GEN,"error":None}

class TakeControl(unittest.TestCase):
    def setUp(self):
        self.temp=tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        root=Path(self.temp.name);root.chmod(0o700)
        owner.RUNTIME=str(root);owner.select_profile(PROFILE)
        parent=Path(owner.SOCKET).parent;parent.mkdir(mode=0o700)
        self.edit=str(parent/"gui-edit-1234-abcd.sock")
        self.lease=parent/owner.serial_lease_name(PRODUCT,SERIAL)
        self.args=(PRODUCT,SERIAL,owner.SOCKET,GEN)
        self.other={"device":"portajohn","owner_identity":"rynk:other","ble_id":'{"id":"other"}',"alias":"Other"}
        self.addCleanup(patch.stopall)
        patch.object(owner,"safe_config",return_value=CFG).start()
        patch.object(owner,"all_configs",return_value={PROFILE:CFG,"board-aabbccddeeff":self.other}).start()
        patch.object(owner,"owned_service",return_value=True).start()
        self.service=patch.object(owner,"ensure_service",return_value=True).start()
        self.unit=patch.object(owner,"effective_unit",return_value={"MainPID":str(PID)}).start()
        self.stamp=patch.object(owner,"handoff_socket_stamp",return_value=STAMP).start()
        self.usb=patch.object(owner,"handoff_usb",return_value={"name":PRODUCT,"usb_serial":SERIAL,"transport":"usb"}).start()
        self.peer=patch.object(owner,"handoff_peer",side_effect=lambda op,*_:STATUS if op=="status" else {"stopped":True}).start()
        self.lock=patch.object(owner,"registry_lock",side_effect=contextlib.nullcontext).start()
        self.cancel=patch.object(owner,"handoff_cancelled",return_value=False).start()
        self.quiesce=patch.object(owner,"wait_handoff_quiescent").start()
        self.quiescent=patch.object(owner,"handoff_unit_quiescent",return_value=True).start()
        self.restore=patch.object(owner,"restore_handoff",return_value=True).start()
        self.fstat=patch.object(owner.os,"fstat",return_value=SimpleNamespace(st_mode=stat.S_IFIFO)).start()
        self.child=MagicMock()
        self.child.pid=555
        self.session={"socket":self.edit,"product":PRODUCT,"serial":SERIAL,"vendor_id":0x4c4b,"product_id":0x4643,"generation":1,"instance":"07"*16}
        self.acquired=patch.object(owner,"wait_handoff_acquired",return_value=self.session).start()
        self.child.poll.side_effect=[None,None]
        self.child.wait.return_value=0
        self.spawn=patch.object(owner.subprocess,"Popen",return_value=self.child).start()

    def test_inspect_cli_read_only_exact_review(self):
        buf=io.StringIO()
        argv=["tmk-rmk-owner","inspect-take-control","--profile",PROFILE,
              "--expected-device",PRODUCT,"--expected-serial",SERIAL,
              "--expected-socket",owner.SOCKET,"--expected-generation",str(GEN)]
        with patch.object(sys,"argv",argv),contextlib.redirect_stdout(buf):
            self.assertEqual(owner.main(),0)
        r=json.loads(buf.getvalue());self.assertEqual(r["state"],"ready");self.assertEqual(r["owner_token"],TOKEN)
        self.assertEqual(r["profile_id"],PROFILE)
        self.peer.assert_called_once_with("status",PID,STAMP)
        self.spawn.assert_not_called();self.restore.assert_not_called();self.lock.assert_not_called()

    def test_review_rejects_wrong_generation_and_board(self):
        self.assertEqual(owner.inspect_take_control(PRODUCT,"rynk:other",owner.SOCKET,GEN)["state"],"blocked")
        self.peer.assert_not_called()
        self.assertEqual(owner.inspect_take_control(PRODUCT,SERIAL,owner.SOCKET,GEN+1)["state"],"blocked")
        self.assertEqual(self.peer.call_args_list,[call("status",PID,STAMP)])
        self.spawn.assert_not_called()

    def test_explicit_take_control_graceful_same_board_only(self):
        self.cancel.side_effect=[False,False,False,False,True]
        buf=io.StringIO()
        with contextlib.redirect_stdout(buf):owner.take_control(*self.args,TOKEN,self.edit)
        receipt=json.loads(buf.getvalue());self.assertEqual(receipt["state"],"acquired");self.assertEqual(receipt["session"],self.session)
        self.acquired.assert_called_once_with(self.child,Path(self.edit),PRODUCT,SERIAL)
        self.assertEqual(self.peer.call_args_list,[call("status",PID,STAMP),call("stop",PID,STAMP)])
        self.quiesce.assert_called_once_with(self.lease)
        self.assertEqual(self.usb.call_count,2)
        args=self.spawn.call_args.args[0]
        self.assertEqual(args,[str(owner.BACKEND),"--serve","--socket",self.edit,"--allow-key-edits","--exact-device","--transport","usb","--device",PRODUCT,"--bound-edit-serial",SERIAL,"--temporary-bound-edit"])
        self.child.stdin.close.assert_called_once()
        self.child.wait.assert_called_once_with(timeout=45)
        self.restore.assert_called_once_with(CFG,self.lease)
        self.child.kill.assert_not_called();self.child.terminate.assert_not_called()

    def test_stale_review_or_cancel_never_stops(self):
        with self.assertRaisesRegex(ValueError,"reviewed owner changed|Reviewed owner changed"):
            owner.take_control(*self.args,"wrong",self.edit)
        self.assertEqual(self.peer.call_args_list,[call("status",PID,STAMP)])
        self.peer.reset_mock();self.cancel.side_effect=[False,True]
        with self.assertRaisesRegex(ValueError,"cancelled"):
            owner.take_control(*self.args,TOKEN,self.edit)
        self.peer.assert_called_once_with("status",PID,STAMP)
        self.spawn.assert_not_called();self.restore.assert_not_called()

    def test_declined_graceful_stop_never_claims(self):
        self.peer.side_effect=[STATUS,{"stopped":False}]
        with self.assertRaisesRegex(ValueError,"refused"):
            owner.take_control(*self.args,TOKEN,self.edit)
        self.spawn.assert_not_called();self.restore.assert_not_called()

    def test_cancel_after_yield_restores_exact_read_only_owner(self):
        self.cancel.side_effect=[False,False,True]
        with self.assertRaisesRegex(ValueError,"cancelled"):
            owner.take_control(*self.args,TOKEN,self.edit)
        self.spawn.assert_not_called()
        self.restore.assert_called_once_with(CFG,self.lease)

    def test_competing_lease_or_failed_acquisition_no_force(self):
        self.quiesce.side_effect=ValueError("other owner")
        with self.assertRaisesRegex(ValueError,"other owner"):
            owner.take_control(*self.args,TOKEN,self.edit)
        self.spawn.assert_not_called();self.restore.assert_called_once_with(CFG,self.lease)
        self.quiesce.side_effect=None;self.restore.reset_mock()
        self.child.poll.return_value=8;self.child.poll.side_effect=None
        self.acquired.side_effect=ValueError("Guarded USB owner did not acquire")
        with self.assertRaisesRegex(ValueError,"did not acquire"):
            owner.take_control(*self.args,TOKEN,self.edit)
        self.restore.assert_called_once_with(CFG,self.lease)
        self.child.kill.assert_not_called();self.child.terminate.assert_not_called()

    def test_unclosed_guarded_child_no_restore_or_kill(self):
        self.cancel.side_effect=[False,False,False,False,True]
        self.child.wait.side_effect=subprocess.TimeoutExpired("fixture",45)
        with self.assertRaisesRegex(ValueError,"still closing"):
            owner.take_control(*self.args,TOKEN,self.edit)
        self.restore.assert_not_called()
        self.child.kill.assert_not_called();self.child.terminate.assert_not_called()

    def test_child_exit_leftover_socket_or_restore_failure_not_clean(self):
        self.cancel.side_effect=[False,False,False,False,True]
        def ready(*args):
            Path(self.edit).write_text("leftover socket fixture")
            return self.session
        self.acquired.side_effect=ready
        with self.assertRaisesRegex(ValueError,"socket still exists"):
            owner.take_control(*self.args,TOKEN,self.edit)
        self.restore.assert_not_called()
        Path(self.edit).unlink()
        self.acquired.side_effect=None
        self.child.poll.side_effect=[None,None]
        self.cancel.side_effect=[False,False,False,False,True]
        self.restore.return_value=False
        with self.assertRaisesRegex(ValueError,"could not be safely restored"):
            owner.take_control(*self.args,TOKEN,self.edit)
        self.child.kill.assert_not_called();self.child.terminate.assert_not_called()

    def test_external_socket_peer_mismatch_no_stop(self):
        # Real handoff_peer code with fake peer credentials: mismatch must
        # reject before sending even one byte, not an external process stop.
        actual=REAL_HANDOFF_PEER
        stream=MagicMock();stream.__enter__.return_value=stream
        import struct
        stream.getsockopt.return_value=struct.pack("3i",PID+1,os.getuid(),0)
        with patch.object(owner,"managed_socket",return_value=stream):
            with self.assertRaisesRegex(ValueError,"changed"):
                actual("stop",PID,STAMP)
        stream.sendall.assert_not_called()
        self.unit.return_value={"MainPID":str(PID+1)}
        with patch.object(owner,"managed_socket") as opened:
            with self.assertRaisesRegex(ValueError,"changed"):actual("stop",PID,STAMP)
            opened.assert_not_called()
        self.unit.return_value={"MainPID":str(PID)}
        self.stamp.return_value=(9,99,42)
        with patch.object(owner,"managed_socket") as opened:
            with self.assertRaisesRegex(ValueError,"changed"):actual("stop",PID,STAMP)
            opened.assert_not_called()

    def test_guarded_readiness_peer_and_session_exact(self):
        import struct
        # No actual socket/device: fake file info, peer and reply bytes.
        info=SimpleNamespace(st_mode=stat.S_IFSOCK|0o600,st_uid=os.getuid(),st_dev=7,st_ino=13)
        stream=MagicMock();stream.__enter__.return_value=stream
        stream.getsockopt.return_value=struct.pack("3i",self.child.pid,os.getuid(),0)
        line={**STATUS,"guarded_single_hid_enabled":True,"session_generation":1,"edit_session":self.session}
        reply=MagicMock();reply.readline.return_value=(json.dumps(line)+"\n").encode()
        stream.makefile.return_value.__enter__.return_value=reply
        with patch.object(Path,"lstat",return_value=info),patch.object(owner.socket,"socket",return_value=stream):
            self.assertEqual(owner.handoff_guarded_status(self.child,Path(self.edit),PRODUCT,SERIAL),self.session)
            stream.sendall.assert_called_once_with(b"status\n")
            stream.sendall.reset_mock()
            stream.getsockopt.return_value=struct.pack("3i",self.child.pid+1,os.getuid(),0)
            with self.assertRaisesRegex(ValueError,"not our exact child"):
                owner.handoff_guarded_status(self.child,Path(self.edit),PRODUCT,SERIAL)
            stream.sendall.assert_not_called()
            stream.getsockopt.return_value=struct.pack("3i",self.child.pid,os.getuid(),0)
            for changed in ({**line,"device":"other"},{**line,"owner_identity":"rynk:other"},{**line,"edit_session":{**self.session,"serial":"rynk:other"}},{**line,"guarded_single_hid_enabled":False}):
                reply.readline.return_value=(json.dumps(changed)+"\n").encode()
                with self.assertRaisesRegex(ValueError,"mismatch"):
                    owner.handoff_guarded_status(self.child,Path(self.edit),PRODUCT,SERIAL)

    def test_clean_inactive_not_restart_delay(self):
        actual=REAL_QUIESCENT
        exact=f"FragmentPath={owner.UNIT_PATH}\nDropInPaths=\nMainPID=0\nActiveState=inactive\nSubState=dead\nResult=success\n"
        with patch.object(owner,"systemctl",return_value=subprocess.CompletedProcess([],0,exact,"")):
            self.assertTrue(actual())
        for change in ("ActiveState=activating","SubState=auto-restart","Result=exit-code","MainPID=44"):
            k=change.split("=")[0]
            text="\n".join(change if line.startswith(k+"=") else line for line in exact.splitlines())+"\n"
            with patch.object(owner,"systemctl",return_value=subprocess.CompletedProcess([],0,text,"")):
                self.assertFalse(actual())
        with patch.object(owner,"systemctl",return_value=subprocess.CompletedProcess([],0,exact.replace("DropInPaths=","DropInPaths=/unsafe"),"")):
            with self.assertRaisesRegex(ValueError,"changed"):actual()

    def test_systemd_execstop_after_clean_self_exit_is_noop(self):
        self.unit.return_value={"MainPID":"0"}
        self.assertTrue(owner.already_exited_service(CFG))
        self.lease.write_text("stale")
        self.assertFalse(owner.already_exited_service(CFG))
        self.lease.unlink()
        self.unit.return_value={"MainPID":str(PID)}
        self.assertFalse(owner.already_exited_service(CFG))

    def test_restore_exact_profile_and_no_other_lease(self):
        actual=REAL_RESTORE
        self.service.return_value=False
        def sysctl(*args,**kwargs):
            self.assertEqual(args,("start",owner.UNIT))
            return subprocess.CompletedProcess(args,0,"","")
        with patch.object(owner,"systemctl",side_effect=sysctl) as ctl:
            self.assertTrue(actual(CFG,self.lease));ctl.assert_called_once()
            ctl.reset_mock();self.lease.write_text("other owner")
            self.assertFalse(actual(CFG,self.lease));ctl.assert_not_called()
            self.lease.unlink()
            self.quiescent.return_value=False
            self.assertFalse(actual(CFG,self.lease));ctl.assert_not_called()
            self.quiescent.return_value=True
            with patch.object(owner,"safe_config",return_value=self.other):
                self.assertFalse(actual(CFG,self.lease));ctl.assert_not_called()

REAL_HANDOFF_PEER=owner.handoff_peer
REAL_RESTORE=owner.restore_handoff
REAL_QUIESCENT=owner.handoff_unit_quiescent
if __name__=="__main__":unittest.main()
