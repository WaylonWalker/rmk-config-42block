# TMK Workbench Hyprland ANR qualification

Status: In progress. The package identities and host settings are verified. The baseline must reproduce before a candidate pass can qualify the mitigation.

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

The baseline produced an ANR dialog during the first 11-second workspace hide, a separate hidden telemetry burst, a fullscreen cover, and hidden startup. It recovered on return and exited 0 on compositor-requested close. This establishes a reproducible baseline inside the nested session. The full matched matrix and measurements are pending. The parent ANR threshold remains 3. The disposable nested session uses its stock threshold of 5 misses with dialogs enabled.
