#!/usr/bin/env python3
"""CI-only stress fixture: slow layout/owner response and rapid synthetic telemetry.
No owner or physical keyboard is opened or stopped by this fixture.
"""
import json
import os
import sys
import time
from pathlib import Path
root=Path(__file__).parent
args=sys.argv[1:]
if args[:2]!=["--socket","/tmp/tmk-desktop-responsiveness-fixture.sock"]:
    sys.exit("unsupported fixture argv")
if args[2:]==["--watch"]:
    (root/"watch.pid").write_text(str(os.getpid()))
    try:
        # Bound this synthetic burst, unlike unbounded malicious stdout.
        for n in range(120000):
            print(json.dumps(dict(connected=True,device="CI-STRESS",transport="usb",layer=0,
                                  profile=0,wpm=n%200)),flush=True)
            if n%100==0: time.sleep(.01)
        time.sleep(30)
    except BrokenPipeError:
        pass
elif args[2:]==["--layout"]:
    (root/"layout.pid").write_text(str(os.getpid()))
    # Cancellation must occur before this response; bogus Late data must not
    # be accepted by the GUI after the operator disconnects.
    time.sleep(25)
    print(json.dumps(dict(connected=True,device="LATE-FIXTURE",transport="usb")),flush=True)
else:
    sys.exit("unsupported fixture command")
