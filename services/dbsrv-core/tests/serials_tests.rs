use dbsrv_core::protocol::ACCOUNTNAME_LENGTH;
use dbsrv_core::protocol::account_types::AccountFile;
use dbsrv_core::protocol::types::{Item, ItemEffect, ItemHandoff};
use dbsrv_core::serials::{
    AccountSerialState, MAX_DEPARTED_ITEMS, SerialSlots, SerialTracker, SerialWorkspace, flatten_account_items,
    infer_serials, infer_serials_with_workspace,
};

fn item(idx: i16, e0: u8, v0: u8) -> Item {
    Item::new(
        idx,
        [
            ItemEffect { effect: e0, value: v0 },
            ItemEffect::default(),
            ItemEffect::default(),
        ],
    )
}

fn acc_name(s: &str) -> [u8; ACCOUNTNAME_LENGTH] {
    let mut b = [0u8; ACCOUNTNAME_LENGTH];
    b[..s.len()].copy_from_slice(s.as_bytes());
    b
}

#[test]
fn four_pass_serial_inference_and_workspace_reuse() {
    let s_same = SerialSlots::equip_offset(0, 1);
    let s_refine = SerialSlots::carry_offset(0, 0);
    let s_src = SerialSlots::carry_offset(0, 1);
    let s_dst = SerialSlots::cargo_offset(3);
    let s_trade = SerialSlots::carry_offset(1, 5);
    let s_new = SerialSlots::carry_offset(2, 0);

    let before = AccountSerialState {
        version: 1,
        items: {
            let mut arr = [0u64; 448];
            arr[s_same] = item(701, 43, 9).to_bits();
            arr[s_refine] = item(1200, 43, 5).to_bits();
            arr[s_src] = item(412, 61, 10).to_bits();
            arr
        },
        serials: {
            let mut arr = [0u64; 448];
            arr[s_same] = 101;
            arr[s_refine] = 102;
            arr[s_src] = 103;
            arr
        },
        gone: Vec::new(),
    };

    let mut now = [0u64; 448];
    now[s_same] = item(701, 43, 9).to_bits();
    now[s_refine] = item(1200, 43, 6).to_bits(); // refined in place -> Pass 3
    now[s_dst] = item(412, 61, 10).to_bits(); // moved to cargo -> Pass 4
    now[s_trade] = item(508, 56, 1).to_bits(); // incoming trade -> Pass 2
    now[s_new] = item(413, 0, 0).to_bits(); // brand new -> 0

    let incoming = [dbsrv_core::serials::IncomingHandoff {
        item: item(508, 56, 1),
        serial: 5555,
    }];
    let mut out = SerialSlots::default();
    let (taken, used) = infer_serials(&now, &before, &incoming, &mut out);
    assert!(taken[s_same]);
    assert!(taken[s_refine]);
    assert!(taken[s_src]);
    assert!(used[0]);
    assert_eq!(out.serials[s_same], 101);
    assert_eq!(out.serials[s_refine], 102);
    assert_eq!(out.serials[s_dst], 103);
    assert_eq!(out.serials[s_trade], 5555);
    assert_eq!(out.serials[s_new], 0);

    // Zero-alloc workspace call must produce exact same result on repeated invocation.
    let mut ws = SerialWorkspace::default();
    let mut out2 = SerialSlots::default();
    infer_serials_with_workspace(&now, &before, &incoming, &mut out2, &mut ws);
    assert_eq!(out2, out);
}

#[test]
fn handoffs_claimed_guard_gone_eviction_and_forget() {
    let mut tracker = SerialTracker::new();

    // Populate giver GIVER with 70 items so saving after clearing > 64 tests MAX_DEPARTED_ITEMS cap.
    let mut giver_file = AccountFile::default();
    giver_file.info.account_name = acc_name("GIVER");
    let mut g_state = AccountSerialState {
        version: 1,
        ..Default::default()
    };
    for (c, slot) in giver_file.chars[0].carry.iter_mut().enumerate().take(64) {
        let it = item((500 + c) as i16, 43, 1);
        *slot = it;
        let idx = SerialSlots::carry_offset(0, c);
        g_state.items[idx] = it.to_bits();
        g_state.serials[idx] = tracker.alloc_serial();
    }
    for (e, slot) in giver_file.chars[0].equip.iter_mut().enumerate().take(8) {
        let it = item((700 + e) as i16, 43, 2);
        *slot = it;
        let idx = SerialSlots::equip_offset(0, e);
        g_state.items[idx] = it.to_bits();
        g_state.serials[idx] = tracker.alloc_serial();
    }
    tracker.insert_state(b"GIVER", g_state);

    let mut recv_file = AccountFile::default();
    recv_file.info.account_name = acc_name("RECV");
    tracker.insert_state(
        b"RECV",
        AccountSerialState {
            version: 1,
            ..Default::default()
        },
    );

    // Live handoff + double-claim prevention + self-handoff rejection.
    let traded = giver_file.chars[0].carry[3];
    recv_file.chars[0].carry[0] = traded;
    let handoffs = [
        ItemHandoff {
            from_account: acc_name("RECV"), // self handoff ignored
            from_char: 0,
            from_carry: 0,
            item: traded,
        },
        ItemHandoff {
            from_account: acc_name("MISSING"),
            from_char: 0,
            from_carry: 0,
            item: traded,
        },
        ItemHandoff {
            from_account: acc_name("GIVER"),
            from_char: 0,
            from_carry: 3,
            item: traded,
        },
        ItemHandoff {
            from_account: acc_name("GIVER"), // duplicate claim blocked by `claimed`
            from_char: 0,
            from_carry: 3,
            item: traded,
        },
    ];
    let recv_items = flatten_account_items(&recv_file);
    let (_ver, mask) = tracker.save_and_assign(b"RECV", &recv_items, &handoffs).unwrap();
    assert_eq!(mask, 1u64 << 2);

    // Giver deletes all 72 items and saves -> `gone` caps at 64.
    let empty_items = [0u64; 448];
    tracker.save_and_assign(b"GIVER", &empty_items, &[]).unwrap();
    let st_after = tracker.state(b"GIVER").unwrap();
    assert_eq!(st_after.gone.len(), MAX_DEPARTED_ITEMS);

    // Delayed handoff resolves from `gone` even after giver saved.
    let delayed = item(510, 43, 1);
    let mut recv2 = flatten_account_items(&recv_file);
    recv2[SerialSlots::carry_offset(0, 1)] = delayed.to_bits();
    let delayed_handoff = ItemHandoff {
        from_account: acc_name("GIVER"),
        from_char: 0,
        from_carry: 10,
        item: delayed,
    };
    let (_v2, m2) = tracker.save_and_assign(b"RECV", &recv2, &[delayed_handoff]).unwrap();
    assert_eq!(m2, 1);

    // Save missing account returns None; forget removes state.
    assert!(tracker.save_and_assign(b"NOPE", &empty_items, &[]).is_none());
    tracker.forget(b"GIVER");
    assert!(tracker.state(b"GIVER").is_none());
}
