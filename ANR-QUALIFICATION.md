# TMK Workbench Hyprland ANR qualification

The packaged mitigation passes the nested Hyprland/NVIDIA responsiveness qualification. The shipped app produced an ANR in every matched hidden scenario. The candidate produced none, and all returns were under 60 ms. The 500 Hz synthetic burst remains a CPU efficiency concern.

## Provenance

| Build | Source | Archive SHA256 | Desktop SHA256 |
| --- | --- | --- | --- |
| Shipped standalone baseline | `456879a0ea2a2a081a718c1407d72e8fd02ca26c` | `fc15849b0608876a7e766ffb5ce9a80d66d73685ae6a2ad8f289ee66705b70c9` | `08bf171829044641ef7e3b188e52af1af9808c955fbfaa66b814989f86c5ba58` |
| Packaged Wayland candidate | `68737f06a98a6c1f19d0b265718fbb457e8d63cc` | `9f08dea22f54b1e09fe7e6f9ef156cba3895a3df5558e40958c2a5df89536f4d` | `21bad217dcc8f80277d8896c75dd3aa9b168e991fe1365118f012bd4d5fa9300` |

The Wayland source fix is `9b0bf58f57212bf8de1bd5b7e18e0348ff9e807f`. Both extracted directories passed all seven package manifest checks. Both use the same packaged `rmk-status` (`1a4b724fc937c76f67bfed4b5fcb33545a6455bee304bba874b8adbce045de5f`) and launcher (`dde7d17bbb1dbf934b3a1f7fb8e6bef48545d83ef2d35b8c3733000f1cc192aa`). GitHub reported success for baseline run [53047872135](https://github.com/WaylonWalker/rmk-config-42block/actions/runs/53047872135) and candidate run [53057559063](https://github.com/WaylonWalker/rmk-config-42block/actions/runs/53057559063).

## Host

Hyprland 0.57.2 (`11cbc6c577b84ffb1edf4df3fc5b6128c3ae6947`), Aquamarine 0.16.0, NVIDIA GeForce RTX 2080 SUPER (PCI `10de:1e81`), NVIDIA kernel driver 620.85.02. Read-only IPC reported ANR dialogs enabled and a three-miss threshold. The pinned Hyprland source shows a 1.5-second timer and checks prior misses before each send. [ANRManager.cpp](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/managers/ANRManager.cpp)

## Test plan

Run `bash ./start-workbench.sh` from each original extracted directory with mount and state isolation. Connect the real packaged status client to a synthetic read-only enrolled BLE owner. Run one Workbench at a time. Check compositor backend, 10 workspace switches with dwell beyond the effective ANR threshold, fullscreen cover, hidden startup, telemetry bursts, ping/pong timing, return latency, hidden CPU and clean close. Record nested and direct host runs separately if both are needed. The eframe migration is gated on a reproduced baseline and a qualifying candidate.

## Pilot checkpoint

The original baseline launched successfully with a synthetic enrolled BLE owner on nested Hyprland 0.57.2 running on the host's RTX 2080 SUPER. Hyprland reported a native Wayland Workbench window, and the process loaded NVIDIA EGL 620.85.02. A process-local EGL vendor selection prevented Mesa software fallback observed during setup. Both builds will use the same selection for the full matrix.

The baseline produced an ANR dialog during the first 11-second workspace hide, a separate hidden telemetry burst, a fullscreen cover, and hidden startup. It recovered on return and exited 0 on compositor-requested close. This establishes a reproducible baseline inside the nested session. The parent ANR threshold remains 3. The disposable nested session uses its stock threshold of 5 misses with dialogs enabled.

## Matched test method

- The compositor ran inside a private mount and network namespace, using a Wayland nested output at 1261×1365 and 60 Hz on the physical host. The nested process had a private runtime, no D-Bus or session-manager access and disabled environment propagation. Every workspace, fullscreen and close command addressed the disposable instance by its private IPC socket.
- Separate private HOME and XDG directories and read-only mounts of the two verified extracts allowed the same `bash ./start-workbench.sh` entry point. The original helper used a read-only `systemctl` stub and unit bytes for registry identity. The original packaged status client used a private synthetic socket serving only `status`, `watch` and `layout`. The only host device mounts were for graphics.
- Each build ran ten hidden workspace dwells with a 20 Hz target telemetry rate, a quiet hidden dwell, a hidden burst with a 500 Hz target, a real fullscreen cover and a startup on an inactive workspace. Each dwell lasted at least 11 seconds versus up to about 9 seconds for five missed 1.5-second ticks from the onset of a stall.
- ANR counts are intervals containing an observed dialog. IPC queried all nested clients approximately every 180 ms, including windows on hidden workspaces. Return time runs from the workspace or cover action through a new configure acknowledgment and subsequent client surface commit, using a four-pixel resize to make a new configure observable. This is a protocol liveness and rendering proxy. It does not measure input-to-paint latency.
- Wayland trace processing retained ping/pong serials and allowlisted protocol timing markers. The pinned compositor reuses xdg-shell serial 1337, so counts or RTT derived from unique serials alone are invalid. The supplemental probe paired sends and replies in order on the Workbench’s xdg-shell resource. It checked paired server/client pong timestamps and the ping cadence to detect cross-client ambiguity. [Pinned xdg-shell implementation](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/protocols/XDGShell.cpp) CPU is Workbench user plus system time as a percentage of one logical CPU during each dwell. Telemetry counts are synthetic socket writes and include a small number of normal-rate writes during the return probe.

## Shipped baseline matrix

The baseline produced an ANR dialog in **10 of 10** regular hidden-workspace intervals and in each of the quiet, burst, fullscreen and hidden-startup intervals. All ten workspace returns committed after 53–95 ms. The separate quiet, burst, fullscreen and hidden-startup returns were 89, 80, 97 and 81 ms, respectively. Both compositor close requests exited 0 within 122 ms.

The baseline Workbench consumed 0.27–0.55% of one logical CPU during regular hidden dwells and 0.18% while quiet. Those low values accompany the observed stall. Under the burst, 947 status frames were written to the synthetic socket. Both launches issued a read-only watch and layout request and the socket received zero unexpected commands.

## Packaged candidate matrix

The candidate produced **zero observed ANR dialogs in 14 hidden intervals**. All ten regular workspace returns committed in 17–31 ms. The quiet, burst, fullscreen and hidden-startup returns were 29, 22, 56 and 24 ms. Both compositor closes exited 0 within 121 ms.

| Hidden scenario | Baseline ANR intervals | Candidate ANR intervals | Candidate Workbench CPU |
| --- | ---: | ---: | ---: |
| 10 workspace hides with 20 Hz target telemetry | 10/10 | 0/10 | 3.94–4.54% |
| Quiet workspace dwell | 1/1 | 0/1 | 1.18% |
| Workspace dwell during 500 Hz target burst | 1/1 | 0/1 | 47.71% |
| Fullscreen coverage | 1/1 | 0/1 | 4.27% |
| Startup on hidden workspace | 1/1 | 0/1 | 3.54% |

The original candidate launcher printed its native Wayland nonblocking swap interval marker. Both Workbench builds reported `xwayland=false` and loaded NVIDIA EGL 620.85.02. Both candidate launches issued a synthetic owner watch and layout request with zero unexpected commands. The candidate burst wrote 5,244 frames in about 11 seconds. The candidate stayed responsive during the burst, with a substantial hidden CPU cost at that artificial load.

## Ordered ping timing

A fresh pair of Workbench runs added two 11-second hidden dwells per build. The candidate answered **15/15** hidden pings while still hidden. The maximum compositor-measured round trip was **0.621 ms**. The baseline answered **1/15** while still hidden and sent the remaining replies on return.

| Hidden dwell | Baseline replies before show | Baseline worst RTT | Candidate replies before show | Candidate worst RTT |
| --- | ---: | ---: | ---: | ---: |
| Regular telemetry | 0/7 | 9.592 s | 7/7 | 0.619 ms |
| Telemetry burst | 1/8 | 9.132 s | 8/8 | 0.621 ms |

## Scope and handoff

- The parent compositor used its physical NVIDIA output. The tested windows used the disposable nested Hyprland Wayland output, with the same hardware and driver. The matched baseline reproduces the reported failure class in that scope. This does not cover direct host workspace transitions, other driver versions, XWayland, or live device/owner state.
- The desktop kernel stack was not sampled. The shipped package behavior and Wayland-only mitigation are consistent with the blocking Glow swap documented upstream. [Upstream eframe fix](https://github.com/emilk/egui/pull/8631)
- Under quiet and regular hidden load the candidate used 1.18% and at most 4.54% of one logical CPU, respectively. The 500 Hz burst used 47.71% of one logical CPU. CPU efficiency under sustained high-rate telemetry remains open. Repeat the same burst with upstream pacing in the separate eframe assessment.
- A package provenance reviewer and a protocol reviewer independently checked the archive and harness approach. A third reviewer audited ANR detection, timing, CPU and evidence limitations. Subsequent source inspection and the ordered probe corrected the repeated-serial timing issue.
- The beta remains hardware-held. Use this evidence to qualify the narrow responsiveness mitigation only. Keep native/browser UI, protected editor and first-flash regression coverage on the isolated eframe assessment branch before considering a release.

### Verified beta for Dot

Download the original [hardware-hold beta artifact](https://github.com/WaylonWalker/rmk-config-42block/actions/runs/53057559063/artifacts/18367553427) from the successful CI run. Verify the candidate SHA256 above, extract, and run `bash ./start-workbench.sh` from that directory. The GitHub artifact records the same archive digest and is retained through 2027-03-31. This handoff uses the exact verified package and excludes the separate migration experiment.

A follow-up confirmed the nested dialog helper's message named Workbench in the stalled baseline. Dialog detection in the matrix scanned all disposable workspaces.
