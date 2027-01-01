#!/usr/bin/env python3
"""Apply one exact experimental repaint change to verified b7 source only."""
import pathlib, subprocess
p=pathlib.Path("tools/rmk-desktop/src/main.rs")
assert p.read_bytes()==subprocess.check_output(["git","show","b7bfc341536534b39cb3c6bdeaca7bc186243cdc:tools/rmk-desktop/src/main.rs"])
s=p.read_text()
old="        ctx.request_repaint_after(frame_poll_interval(backlog, ctx.input(|i| i.focused)));"
new="        ctx.request_repaint_after(self.workbench_poll_interval(backlog, ctx.input(|i| i.focused)));"
assert s.count(old)==1
s=s.replace(old,new)
point="    fn diagnostic_snapshot(&self,layer:Option<usize>)->Option<maintenance_diagnostics::Snapshot>{"
assert s.count(point)==1
method="""    // Experimental bounded relaxation ONLY in detached, empty, settled UI.
    // Discovery deadlines and completion wakeups remain independent.
    // Keep the normal cadence for every active route, watcher, pending
    // operation, recovery, selected board, or populated inventory.
    fn empty_idle_view(&self)->bool {
        if !self.discovery_quiescent() || self.monitoring || self.selected.is_some() ||
            self.socket.is_some() || self.status.is_some() || self.layout.is_some() ||
            !self.devices.is_empty() || self.usb_replug.is_some() || self.usb_reconnecting ||
            self.selected_profile.is_some() || self.expected_profile.is_some() ||
            self.launch_profile.is_some() || self.adding_board || self.enrollment_usb.is_some() ||
            self.enrollment_ble.is_some() || self.pending_usb_edit.is_some() ||
            self.usb_readiness.job.is_some() || self.serial_lease_review.is_some() ||
            self.ephemeral_usb || self.ephemeral_ble || self.practice_open ||
            self.wiring_guide.open || self.registry.as_ref().is_some_and(|r|!r.profiles.is_empty()) ||
            self.owner_state.as_ref().is_some_and(|o|o.configured||o.active) { return false }
        #[cfg(target_os="linux")]
        if self.remember_intent.is_some() || self.direct_edit_readiness.job.is_some() ||
            self.direct_edit_uncertain || self.takeover_uncertain || self.acquired_edit_session.is_some() {
            return false
        }
        true
    }
    fn workbench_poll_interval(&self,backlog:bool,focused:bool)->Duration{
        if !backlog && self.empty_idle_view() {Duration::from_secs(1)}
        else {frame_poll_interval(backlog,focused)}
    }
"""
s=s.replace(point,method+point)
test_point="    fn test_viewer()->(Desktop,Receiver<Request>){"
assert s.count(test_point)==1
test="""    #[test]
    fn empty_idle_poll_keeps_all_active_paths_fast() {
        let (mut d,_)=test_viewer();
        for focused in [true,false] {
            assert_eq!(d.workbench_poll_interval(false,focused),frame_poll_interval(false,focused));
        }
        d.socket=None; d.monitoring=false;
        for focused in [true,false] {
            assert_eq!(d.workbench_poll_interval(false,focused),Duration::from_secs(1));
            assert_eq!(d.workbench_poll_interval(true,focused),Duration::from_millis(8));
        }
        d.busy=true;
        assert_eq!(d.workbench_poll_interval(false,true),Duration::from_millis(150));
        d.busy=false;
        d.usb_reconnecting=true;
        assert_eq!(d.workbench_poll_interval(false,false),Duration::from_millis(350));
        d.usb_reconnecting=false;
        d.game_open=true;
        assert_eq!(d.workbench_poll_interval(false,true),Duration::from_millis(150));
        d.game_open=false;
        d.wiring_guide.open=true;
        assert_eq!(d.workbench_poll_interval(false,true),Duration::from_millis(150));
        d.wiring_guide.open=false;
        d.pending_refresh=Some(1);
        assert_eq!(d.workbench_poll_interval(false,false),Duration::from_millis(350));
        d.pending_refresh=None;
        d.devices.push(Device::default());
        assert_eq!(d.workbench_poll_interval(false,true),Duration::from_millis(150));
    }
"""
s=s.replace(test_point,test+test_point)
p.write_text(s)
