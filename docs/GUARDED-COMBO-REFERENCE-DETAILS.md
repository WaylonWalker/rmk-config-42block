# Guarded combo refusal details — source-only candidate
For a bound editor preview the actual guard reads every advertised combo slot.
If current or proposed action matches a trigger or output, refusal now lists
matching zero-based slot, specific layer or all layers, typed triggers, typed
output, match roles, and no-write warning. Empty sentinel slots excluded.
Only typed User(n) and live BLE-enabled profile count n<advertised count label
BLE profile n zero-based; pinned upstream c803cdf [user_action.rs](https://github.com/rmk-rs/rmk/blob/c803cdf737f6f0b3395a7a0021434176a7009082/rmk/src/keyboard/user_action.rs)
selects profile on press and may re-pair after five-second hold. Other User
actions stay generic. No source-based assumption about live keymap/combos.
Reference details scroll within dialog; no mutation policy change. Legacy
preview and machine-readable plan codes unchanged. Future advanced preserve
path must separately present prospective reachability, exact typed allowed
outputs and explicit owner consent, then exact single-key/readback + unchanged
combo verification and relock. Bootloader/bond reset/unknown outcomes are
not eligible; no combo deletion or modification authorized.
