// Appended to exact upstream host-only keyboard test module.
const USAGE_WINDOW: aggregate_lab::Window = aggregate_lab::Window {
    identity: aggregate_lab::Identity {device_tag:7,layout:[1;32],firmware:[2;32]},nonce:1
};
fn aggregate_fixture(layers:u8) -> aggregate_lab::Usage<4,12,16> {
    let positions=core::array::from_fn(|c|aggregate_lab::Position{row:0,col:c as u8});
    let mut lab=aggregate_lab::Usage::new(positions,1,4,layers).unwrap();
    lab.enable(USAGE_WINDOW,true).unwrap();
    lab.advance_coverage(1000);
    lab
}
#[test]
fn aggregate_queue_replay_layer_combo() {
    block_on(async {
        let mut config=BehaviorConfig::default();
        config.combo.combos[0]=Some(Combo::new(rmk_types::combo::Combo::new([mo!(1),k!(W)],k!(X),Some(0))));
        config.combo.combos[1]=Some(Combo::new(rmk_types::combo::Combo::new([k!(C),k!(E)],k!(Z),Some(0))));
        let behavior: &'static mut BehaviorConfig=Box::leak(Box::new(config));
        let per_key:&'static PositionalConfig<1,4>=Box::leak(Box::new(PositionalConfig::default()));
        let layers=[[[mo!(1),k!(W),k!(C),k!(E)]],[[a!(Transparent),a!(Transparent),k!(D),a!(Transparent)]]];
        let data=Box::leak(Box::new(crate::keymap::KeymapData::new(layers)));
        let keymap=Box::leak(Box::new(KeyMap::new(data,behavior,per_key).await));
        let mut kb=Keyboard::new(keymap);
        kb.aggregate_lab=Some(aggregate_fixture(2));
        kb.process_inner(KeyboardEvent::key(0,0,true)).await;
        embassy_time::MockDriver::get().advance(Duration::from_millis(10));
        kb.process_inner(KeyboardEvent::key(0,2,true)).await;
        embassy_time::MockDriver::get().advance(Duration::from_millis(100));
        kb.process_queued(None).await;
        assert_eq!(kb.held_keycodes()[0],HidKeyCode::D);
        kb.process_inner(KeyboardEvent::key(0,2,false)).await;
        kb.process_inner(KeyboardEvent::key(0,0,false)).await;
        assert_eq!(kb.keymap.active_layer(),0);
        kb.process_inner(KeyboardEvent::key(0,2,true)).await;
        kb.process_inner(KeyboardEvent::key(0,3,true)).await;
        assert_eq!(kb.held_keycodes()[0],HidKeyCode::Z);
        kb.process_inner(KeyboardEvent::key(0,2,false)).await;
        kb.process_inner(KeyboardEvent::key(0,3,false)).await;
        kb.process_inner(KeyboardEvent::keycode(HidKeyCode::Q,true)).await;
        kb.process_inner(KeyboardEvent::keycode(HidKeyCode::Q,false)).await;
        let report=kb.aggregate_lab.as_ref().unwrap().snapshot(USAGE_WINDOW).unwrap();
        assert_eq!(report.counts,&[1,0,1,1,0,0,1,0]);
        assert_eq!(report.coverage.counted_presses,4);
        assert!(report.coverage.complete(report.pending_unresolved));
        std::println!("aggregate queue exact layer reread, combo members, synthesized ignored: {:?}",report.counts);
    });
}
#[test]
fn aggregate_queue_latency() {
    block_on(async {
        let config=Box::leak(Box::new(BehaviorConfig::default()));
        let per_key:&'static PositionalConfig<1,4>=Box::leak(Box::new(PositionalConfig::default()));
        let data=Box::leak(Box::new(crate::keymap::KeymapData::new([[[a!(No);4]]])));
        let keymap=Box::leak(Box::new(KeyMap::new(data,config,per_key).await));
        let mut kb=Keyboard::new(keymap);
        // Actual synchronous queue steps, no I/O or mock-clock delays.
        // Same synthetic physical No binding, 5 paired rounds; wall clock
        // host only, not a firmware latency or physical performance claim.
        const N:u32=20_000;
        let mut run=|enabled:bool|{
            kb.aggregate_lab=enabled.then(||aggregate_fixture(1));
            let start=std::time::Instant::now();
            for _ in 0..N {
                assert!(std::hint::black_box(kb.next_queue_step(Some(KeyboardEvent::key(0,0,true)))).is_none());
                assert!(std::hint::black_box(kb.next_queue_step(Some(KeyboardEvent::key(0,0,false)))).is_none());
            }
            let ns=start.elapsed().as_nanos();
            if enabled {
                let report=kb.aggregate_lab.as_ref().unwrap().snapshot(USAGE_WINDOW).unwrap();
                assert_eq!(report.coverage.counted_presses,N as u64);
                assert!(report.coverage.complete(report.pending_unresolved));
            }
            ns/N as u128
        };
        for i in 0..5 {
            let (base,enabled)=if i%2==0{(run(false),run(true))}else{let e=run(true);(run(false),e)};
            std::println!("aggregate-host-pair round={i}, base_ns={base}, enabled_ns={enabled}");
        }
        std::println!("aggregate-host-layout held_key_bytes={} keyboard_bytes={} usage_bytes={}",
           core::mem::size_of::<HeldKey>(),core::mem::size_of::<Keyboard<'static>>(),
           core::mem::size_of::<aggregate_lab::Usage<4,12,16>>());
    });
}

#[test]
fn aggregate_queue_previous_morse_reread() {
    block_on(async {
        let mut config=BehaviorConfig::default();
        config.morse.default_profile.set_quick_tap_timeout_ms(200);
        let mut morse=rmk_types::morse::Morse::default();
        let _=morse.put(rmk_types::morse::TAP,Action::LayerToggle(2));
        let _=morse.put(rmk_types::morse::TAP.followed_by_tap(),Action::Key(KeyCode::Hid(HidKeyCode::Z)));
        let _=config.morse.morses.push(morse);
        let behavior:&'static mut BehaviorConfig=Box::leak(Box::new(config));
        let per_key:&'static PositionalConfig<1,4>=Box::leak(Box::new(PositionalConfig::default()));
        let layers=[
            [[k!(A),mo!(1),a!(No),a!(No)]],
            [[KeyAction::Morse(0),a!(Transparent),a!(Transparent),a!(Transparent)]],
            [[k!(C),a!(Transparent),a!(Transparent),a!(Transparent)]],
        ];
        let data=Box::leak(Box::new(crate::keymap::KeymapData::new(layers)));
        let keymap=Box::leak(Box::new(KeyMap::new(data,behavior,per_key).await));
        let mut kb=Keyboard::new(keymap);
        kb.aggregate_lab=Some(aggregate_fixture(3));
        kb.keymap.activate_layer(1);
        kb.process_inner(KeyboardEvent::key(0,0,true)).await;
        kb.process_inner(KeyboardEvent::key(0,0,false)).await;
        kb.keymap.deactivate_layer(1);
        assert_eq!(kb.held_buffer.keys.len(),1);
        let now=Instant::now();
        for i in 0..15u8 {
            kb.held_buffer.push(HeldKey::new(KeyboardEventSource::Virtual(i),k!(A),
                KeyState::Held{action:Action::No,is_tap:false},now,i));
        }
        assert!(kb.held_buffer.keys.is_full());
        kb.process_inner(KeyboardEvent::key(0,0,true)).await;
        assert_eq!(kb.held_keycodes()[0],HidKeyCode::C);
        kb.process_inner(KeyboardEvent::key(0,0,false)).await;
        let report=kb.aggregate_lab.as_ref().unwrap().snapshot(USAGE_WINDOW).unwrap();
        assert_eq!(report.counts,&[0,0,0,0,1,0,0,0,1,0,0,0]);
        assert_eq!(report.coverage.counted_presses,2);
        assert!(report.coverage.complete(report.pending_unresolved));
        std::println!("aggregate host previous Morse physical press requeued at layer2 exactly once");
    });
}

#[test]
fn aggregate_queue_sticky_before_press_reread() {
    block_on(async {
        let mut config=BehaviorConfig::default();
        config.sticky_key.default_profile.release_on.key=rmk_types::sticky::StickyOnKeyReleaseMode::BeforePress;
        let behavior:&'static mut BehaviorConfig=Box::leak(Box::new(config));
        let per_key:&'static PositionalConfig<1,4>=Box::leak(Box::new(PositionalConfig::default()));
        let sticky=KeyAction::Sticky(Action::LayerOn(1),rmk_types::sticky::STICKY_PROFILE_DEFAULT);
        let layers=[[[sticky,k!(W),a!(No),a!(No)]],[[a!(Transparent),k!(D),a!(Transparent),a!(Transparent)]]];
        let data=Box::leak(Box::new(crate::keymap::KeymapData::new(layers)));
        let keymap=Box::leak(Box::new(KeyMap::new(data,behavior,per_key).await));
        let mut kb=Keyboard::new(keymap);
        kb.aggregate_lab=Some(aggregate_fixture(2));
        kb.process_inner(KeyboardEvent::key(0,0,true)).await;
        kb.process_inner(KeyboardEvent::key(0,0,false)).await;
        assert_eq!(kb.keymap.active_layer(),1);
        kb.process_inner(KeyboardEvent::key(0,1,true)).await;
        assert_eq!(kb.keymap.active_layer(),0);
        assert_eq!(kb.held_keycodes()[0],HidKeyCode::W);
        kb.process_inner(KeyboardEvent::key(0,1,false)).await;
        let report=kb.aggregate_lab.as_ref().unwrap().snapshot(USAGE_WINDOW).unwrap();
        assert_eq!(report.counts,&[1,1,0,0,0,0,0,0]);
        assert_eq!(report.coverage.counted_presses,2);
        assert!(report.coverage.complete(report.pending_unresolved));
        std::println!("aggregate sticky before-press reread layer0, counted once");
    });
}

#[test]
fn aggregate_queue_delayed_combo_member_arrival_layer() {
    block_on(async {
        let mut config=BehaviorConfig::default();
        config.combo.combos[0]=Some(Combo::new(rmk_types::combo::Combo::new([k!(C),k!(E)],k!(Z),Some(1))));
        config.combo.combos[1]=Some(Combo::new(rmk_types::combo::Combo::new([k!(C),k!(E),k!(W)],k!(X),Some(1))));
        let behavior:&'static mut BehaviorConfig=Box::leak(Box::new(config));
        let per_key:&'static PositionalConfig<1,4>=Box::leak(Box::new(PositionalConfig::default()));
        let layers=[[[a!(No);4]],[[k!(C),k!(E),k!(W),a!(No)]]];
        let data=Box::leak(Box::new(crate::keymap::KeymapData::new(layers)));
        let keymap=Box::leak(Box::new(KeyMap::new(data,behavior,per_key).await));
        let mut kb=Keyboard::new(keymap);
        kb.aggregate_lab=Some(aggregate_fixture(2));
        kb.keymap.activate_layer(1);
        kb.process_inner(KeyboardEvent::key(0,0,true)).await;
        kb.process_inner(KeyboardEvent::key(0,1,true)).await;
        assert_eq!(kb.held_keycodes()[0],HidKeyCode::No);
        // This release resets the source's live layer cache before the
        // delayed shorter chord is consumed; count the saved arrival layer.
        kb.process_inner(KeyboardEvent::key(0,0,false)).await;
        kb.process_inner(KeyboardEvent::key(0,1,false)).await;
        let report=kb.aggregate_lab.as_ref().unwrap().snapshot(USAGE_WINDOW).unwrap();
        assert_eq!(report.counts,&[0,0,0,0,1,1,0,0]);
        assert_eq!(report.coverage.counted_presses,2);
        assert!(report.coverage.complete(report.pending_unresolved));
        std::println!("aggregate delayed combo retained ingress layer through source release cache reset");
    });
}
