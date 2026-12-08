//! Comprehensive unit & property-based (`proptest`) verification crucible for `tmclient-net`.

#![forbid(unsafe_code)]

use proptest::prelude::*;
use tmclient_net::NetError;
use tmclient_net::cipher::{decrypt_packet_scalar, decrypt_packet_simd, encrypt_packet_scalar, encrypt_packet_simd};
use tmclient_net::header::{
    HEADER_SIZE, INIT_CODE, PacketHeader, RECV_BUFFER_SIZE, SEND_BUFFER_SIZE, next_send_queue_keyword,
    verify_recv_queue_keyword,
};
use tmclient_net::prng::{Fnv1a64, W2Rng};
use tmclient_net::session::{ClientNetSession, ReadErrorCode};

#[test]
fn error_display_and_header_validation() {
    let e1 = NetError::Disconnected;
    let e2 = NetError::PacketTooSmall {
        needed: 12,
        available: 5,
    };
    let e3 = NetError::BufferOverflow {
        attempted: 140_000,
        capacity: RECV_BUFFER_SIZE,
    };
    assert!(e1.to_string().contains("disconnected"));
    assert!(e2.to_string().contains("needed at least 12"));
    assert!(e3.to_string().contains("140000"));

    let mut short = [0u8; 8];
    assert_eq!(
        PacketHeader::decode(&short),
        Err(NetError::PacketTooSmall {
            needed: HEADER_SIZE,
            available: 8
        })
    );
    assert_eq!(
        PacketHeader::default().encode(&mut short),
        Err(NetError::PacketTooSmall {
            needed: HEADER_SIZE,
            available: 8
        })
    );
}

#[test]
fn cipher_error_bounds_checks() {
    let mut short_plain = [0u8; 10];
    let mut wire = [0u8; 24];
    assert!(encrypt_packet_scalar(&mut short_plain, &mut wire, 1, 0).is_err());
    assert!(encrypt_packet_simd(&mut short_plain, &mut wire, 1, 0).is_err());

    let mut plain = [0u8; 20];
    let mut short_wire = [0u8; 16];
    assert!(encrypt_packet_scalar(&mut plain, &mut short_wire, 1, 0).is_err());
    assert!(encrypt_packet_simd(&mut plain, &mut short_wire, 1, 0).is_err());

    assert!(decrypt_packet_scalar(&short_plain, &mut wire).is_err());
    assert!(decrypt_packet_simd(&short_plain, &mut wire).is_err());
    assert!(decrypt_packet_scalar(&wire, &mut short_wire).is_err());
    assert!(decrypt_packet_simd(&wire, &mut short_wire).is_err());
}

#[test]
fn recv_and_send_keyword_edge_cases_including_signed_char_fix() {
    // 1. SendQueue with 0xFF must yield Some(0) without consuming PRNG, then None past 16.
    let mut sq = [0xFFu8; 16];
    sq[1] = 0x80;
    let mut sc = 0;
    assert_eq!(next_send_queue_keyword(&sq, &mut sc), Some(0x00));
    assert_eq!(next_send_queue_keyword(&sq, &mut sc), Some(0x7F));
    sc = 16;
    assert_eq!(next_send_queue_keyword(&sq, &mut sc), None);

    // 2. RecvQueue regression: qKeyword = 0x05 -> ~qKeyword = 0xFA (>= 0x80).
    let mut rq = [0u8; 16];
    rq[0] = 0x05;
    let mut rc = 0;
    assert!(verify_recv_queue_keyword(&rq, &mut rc, &[0; 4], 0xFA));
    assert_eq!(rc, 1);

    // 3. RecvQueue > 15 rolling encode_bytes branches (tb == 0 -> encode[3] -> 13; sum == prod).
    rc = 16;
    // All zero encode_bytes: tb = 13, prod = 0, sum = 0 -> sum == prod -> q = encode[0] = 0 -> !0 = 0xFF.
    assert!(verify_recv_queue_keyword(&rq, &mut rc, &[0, 0, 0, 0], 0xFF));
    // encode_bytes[0] == 0, encode_bytes[3] = 2: tb = 2, prod = 3*2 = 6, sum = 4+2 = 6 -> q = encode[0] = 0 -> 0xFF.
    assert!(verify_recv_queue_keyword(&rq, &mut rc, &[0, 3, 4, 2], 0xFF));
    // Non-equal sum != prod: tb = 5, prod = 2*5 = 10, sum = 20+3 = 23 -> q = 13 -> !13 = 0xF2.
    assert!(verify_recv_queue_keyword(&rq, &mut rc, &[5, 2, 20, 3], !13u8));
    assert!(!verify_recv_queue_keyword(&rq, &mut rc, &[5, 2, 20, 3], 0x00));
}

#[test]
fn session_alignment_handshake_and_malformed_frame_defenses() {
    let mut rng = W2Rng::new(123);
    let mut sess = ClientNetSession::default();
    assert!(!sess.is_initialized());

    // Disconnected guards:
    let mut msg14 = [0u8; 14];
    assert_eq!(
        sess.add_message(&mut msg14, None, 1, &mut rng),
        Err(NetError::Disconnected)
    );
    assert_eq!(sess.err_count, 10);
    assert_eq!(sess.add_raw_message(&msg14), Err(NetError::Disconnected));

    sess.set_connection_state(true, false);
    assert_eq!(
        sess.add_message(&mut [0u8; 8], None, 1, &mut rng),
        Err(NetError::PacketTooSmall {
            needed: 12,
            available: 8
        })
    );
    assert_eq!(
        sess.add_raw_message(&[0u8; 8]),
        Err(NetError::PacketTooSmall {
            needed: 12,
            available: 8
        })
    );

    // Partial handshake (< 4 bytes) returns Ok(None); bad INIT_CODE returns InvalidFrame.
    sess.append_recv(&[0x11, 0xF3]).unwrap();
    assert_eq!(sess.read_message(&[0; 4]), Ok(None));
    sess.append_recv(&[0x00, 0x00]).unwrap();
    let rej = sess.read_message(&[0; 4]).unwrap_err();
    assert_eq!(rej.error_code, ReadErrorCode::InvalidFrame);

    // Reset with valid handshake + odd-sized 14-byte packet + 24-byte packet -> verify 8-byte alignment!
    sess.reset(true, false);
    let mut tx = ClientNetSession::new_connected();
    tx.send_queue[0] = 0xFF; // exercises Some(0) SendQueue branch
    PacketHeader {
        size: 14,
        keyword: 0,
        checksum: 0,
        msg_type: 0x0101,
        id: 2,
        tick: 0,
    }
    .encode(&mut msg14)
    .unwrap();
    msg14[12..14].copy_from_slice(&[0xAB, 0xCD]);
    tx.add_message(&mut msg14, None, 500, &mut rng).unwrap();

    let mut msg24 = [0u8; 24];
    PacketHeader {
        size: 24,
        keyword: 0,
        checksum: 0,
        msg_type: 0x0114,
        id: 3,
        tick: 0,
    }
    .encode(&mut msg24)
    .unwrap();
    msg24[16..24].copy_from_slice(&0x0102_0304_0506_0708u64.to_le_bytes());
    tx.add_message(&mut msg24, Some(77), 501, &mut rng).unwrap();

    sess.append_recv(&INIT_CODE.to_le_bytes()).unwrap();
    // Feed partial header first (< 12 bytes after INIT_CODE):
    sess.append_recv(&tx.pending_send_bytes()[..6]).unwrap();
    assert_eq!(sess.read_message(&[0; 4]), Ok(None));
    assert!(sess.is_initialized());
    // Feed remaining 8 bytes of first packet + partial second packet (10 bytes of 24):
    sess.append_recv(&tx.pending_send_bytes()[6..24]).unwrap();
    let out1 = sess.read_message(&[0; 4]).unwrap().unwrap();
    assert_eq!(out1.len, 14);
    assert_eq!(sess.last_message().as_ptr() as usize % 8, 0);
    // Partial second packet (size 24 > avail 10):
    assert_eq!(sess.read_message(&[0; 4]), Ok(None));
    // Feed rest of second packet:
    sess.append_recv(&tx.pending_send_bytes()[24..38]).unwrap();
    let out2 = sess.read_message(&[0; 4]).unwrap().unwrap();
    assert_eq!(out2.len, 24);
    // Even though packet 2 started at unaligned wire offset 4 + 14 = 18 (% 8 == 2),
    // last_message() is still strictly 8-byte aligned!
    assert_eq!(sess.last_message().as_ptr() as usize % 8, 0);
    assert_eq!(&sess.last_message()[16..24], &0x0102_0304_0506_0708u64.to_le_bytes());

    tx.advance_sent(14);
    assert_eq!(tx.pending_send_bytes().len(), 24);
    tx.refresh_send_buffer();
    tx.advance_sent(24);
    assert!(tx.pending_send_bytes().is_empty());
    tx.refresh_send_buffer();
}

#[test]
fn raw_message_framing_and_overflow_guards() {
    let mut sess = ClientNetSession::new_connected();
    // Zero-size raw header (previously infinite-looped ReadMessage2!):
    sess.append_recv(&[0u8; 16]).unwrap();
    let rej = sess.read_raw_message().unwrap_err();
    assert_eq!(rej.error_code, ReadErrorCode::InvalidFrame);
    assert_eq!(sess.recv_pos, 0);

    // Valid 16-byte raw message (partial then complete):
    let mut raw = [0u8; 16];
    raw[0..2].copy_from_slice(&16u16.to_le_bytes());
    raw[12..16].copy_from_slice(b"RAW!");
    sess.append_recv(&raw[..12]).unwrap();
    assert_eq!(sess.read_raw_message(), Ok(None));
    sess.append_recv(&raw[12..16]).unwrap();
    assert_eq!(sess.read_raw_message(), Ok(Some(16)));
    assert_eq!(&sess.last_message()[12..16], b"RAW!");
    assert_eq!(sess.read_raw_message(), Ok(None));

    // Overflow checks on send_pos / recv_pos:
    sess.send_pos = SEND_BUFFER_SIZE - 8;
    let mut rng = W2Rng::new(1);
    assert!(matches!(
        sess.add_message(&mut raw, None, 0, &mut rng),
        Err(NetError::BufferOverflow { .. })
    ));
    assert!(matches!(
        sess.add_raw_message(&raw),
        Err(NetError::BufferOverflow { .. })
    ));
    sess.recv_pos = RECV_BUFFER_SIZE - 4;
    assert!(matches!(sess.append_recv(&raw), Err(NetError::BufferOverflow { .. })));

    sess.set_connection_state(false, false);
    assert_eq!(sess.send_pos, 0);
    assert_eq!(sess.recv_pos, 0);

    let mut fnv = Fnv1a64::default();
    fnv.write_u32(1);
    fnv.write_i32(-1);
    fnv.write_u64(2);
    assert_ne!(fnv.finish(), 0);
}

#[test]
fn session_scalar_mode_errors_and_compaction_edges() {
    let mut rng = W2Rng::new(99);
    assert!(rng.next_i32() >= 0);

    let mut tx = ClientNetSession::new_connected();
    let mut rx = ClientNetSession::new_connected();
    tx.set_simd_enabled(false);
    rx.set_simd_enabled(false);

    // 1. KeywordMismatch when RecvQueue is populated with mismatched byte:
    rx.recv_queue[0] = 0x22;
    let mut pkt = [0u8; 20];
    PacketHeader {
        size: 20,
        keyword: 0,
        checksum: 0,
        msg_type: 0x0400,
        id: 7,
        tick: 0,
    }
    .encode(&mut pkt)
    .unwrap();
    pkt[12..20].copy_from_slice(b"SCALAR!!");
    tx.add_message(&mut pkt, Some(0x55), 77, &mut rng).unwrap();
    rx.append_recv(tx.pending_send_bytes()).unwrap();
    let rej = rx.read_message(&[0; 4]).unwrap_err();
    assert_eq!(rej.error_code, ReadErrorCode::KeywordMismatch);

    // 2. Scalar clean decode + corrupted checksum decode (ErrorCode = 1):
    rx.reset(true, true);
    rx.append_recv(tx.pending_send_bytes()).unwrap();
    let ok_out = rx.read_message(&[0; 4]).unwrap().unwrap();
    assert_eq!(ok_out.error_code, ReadErrorCode::None);
    assert_eq!(&rx.last_message()[12..20], b"SCALAR!!");

    let mut bad_wire = tx.pending_send_bytes().to_vec();
    bad_wire[3] ^= 0x01;
    rx.append_recv(&bad_wire).unwrap();
    let bad_out = rx.read_message(&[0; 4]).unwrap().unwrap();
    assert_eq!(bad_out.error_code, ReadErrorCode::ChecksumMismatch);

    // 3. Invalid encrypted header Size (< 12) resets cursors:
    rx.append_recv(&[4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]).unwrap();
    let rej_sz = rx.read_message(&[0; 4]).unwrap_err();
    assert_eq!(rej_sz.error_code, ReadErrorCode::InvalidFrame);
    assert_eq!(rx.recv_pos, 0);

    // 4. Empty buffer compaction + out-of-order sent_pos safety guard:
    rx.refresh_recv_buffer();
    rx.proc_pos = 0;
    rx.append_recv(&bad_wire).unwrap();
    rx.proc_pos = 4;
    rx.refresh_recv_buffer();
    assert_eq!(rx.proc_pos, 0);
    assert_eq!(rx.recv_pos, bad_wire.len() - 4);

    tx.sent_pos = tx.send_pos + 1;
    assert!(tx.pending_send_bytes().is_empty());
}

#[test]
fn workload_and_cli_binary_parity_execution() {
    let (d_simd, c_simd) = tmclient_net::workload::run_workload(4, 96, true);
    let (d_scal, c_scal) = tmclient_net::workload::run_workload(4, 96, false);
    assert_eq!(d_simd, d_scal);
    assert_eq!(c_simd, c_scal);

    let bin = env!("CARGO_BIN_EXE_tmclient-net-cli");
    let bench_out = std::process::Command::new(bin)
        .args(["--bench", "2", "32", "--scalar"])
        .output()
        .unwrap();
    assert!(bench_out.status.success());
    let stdout = String::from_utf8_lossy(&bench_out.stdout);
    assert!(stdout.contains("COMBINED "));
    assert!(stdout.contains("TIME_MS "));

    let parity_out = std::process::Command::new(bin)
        .args(["--parity", "2", "32"])
        .output()
        .unwrap();
    assert!(parity_out.status.success());
    let p_stdout = String::from_utf8_lossy(&parity_out.stdout);
    assert!(p_stdout.contains("DIGEST 0 "));
    assert!(p_stdout.contains("DIGEST 1 "));

    let bad_out = std::process::Command::new(bin).arg("--unknown-mode").output().unwrap();
    assert_eq!(bad_out.status.code(), Some(2));
}

#[test]
fn external_ffi_helpers_cover_handshake_decrypt_raw_and_compaction() {
    use tmclient_net::external::{
        ExternalRecvState, compact_ring_buffer, frame_and_decrypt_external, frame_raw_external,
    };

    let mut ring = [0u8; 32];
    ring[4..10].copy_from_slice(b"DERUST");
    let mut w = 10;
    let mut r = 4;
    compact_ring_buffer(&mut ring, &mut w, &mut r);
    assert_eq!((w, r), (6, 0));
    assert_eq!(&ring[..6], b"DERUST");
    // Out-of-bounds / negative cursors reset safely:
    w = 999;
    r = 1;
    compact_ring_buffer(&mut ring, &mut w, &mut r);
    assert_eq!((w, r), (0, 0));
    w = 2;
    r = 5;
    compact_ring_buffer(&mut ring, &mut w, &mut r);
    assert_eq!((w, r), (0, 0));

    let mut rng = W2Rng::new(55);
    let mut tx = ClientNetSession::new_connected();
    let mut plain = [0u8; 20];
    PacketHeader {
        size: 20,
        keyword: 0,
        checksum: 0,
        msg_type: 0x036C,
        id: 9,
        tick: 0,
    }
    .encode(&mut plain)
    .unwrap();
    plain[12..20].copy_from_slice(b"EXTERNAL");
    tx.add_message(&mut plain, Some(0x33), 888, &mut rng).unwrap();

    let mut recv_buf = vec![0u8; RECV_BUFFER_SIZE];
    let mut aligned_out = vec![0u8; RECV_BUFFER_SIZE];
    recv_buf[0..4].copy_from_slice(&INIT_CODE.to_le_bytes());
    recv_buf[4..24].copy_from_slice(tx.pending_send_bytes());

    let mut recv_pos = 2;
    let mut proc_pos = 0;
    let mut init = 0;
    let mut recv_count = 0;
    let rq = [0u8; 16];
    let eb = [0u8; 4];
    // Partial handshake:
    let mut st = ExternalRecvState {
        recv_pos: &mut recv_pos,
        proc_pos: &mut proc_pos,
        init: &mut init,
        recv_queue: &rq,
        recv_count: &mut recv_count,
        encode_bytes: &eb,
    };
    assert_eq!(
        frame_and_decrypt_external(&recv_buf, &mut st, &mut aligned_out),
        Ok(None)
    );
    // Partial header:
    *st.recv_pos = 10;
    assert_eq!(
        frame_and_decrypt_external(&recv_buf, &mut st, &mut aligned_out),
        Ok(None)
    );
    assert_eq!(*st.init, 1);
    // Partial payload:
    *st.recv_pos = 18;
    assert_eq!(
        frame_and_decrypt_external(&recv_buf, &mut st, &mut aligned_out),
        Ok(None)
    );
    // Complete frame:
    *st.recv_pos = 24;
    let out = frame_and_decrypt_external(&recv_buf, &mut st, &mut aligned_out)
        .unwrap()
        .unwrap();
    assert_eq!(out.error_code, ReadErrorCode::None);
    assert_eq!(&aligned_out[12..20], b"EXTERNAL");
    assert_eq!((*st.recv_pos, *st.proc_pos), (0, 0));

    // Bad INIT_CODE:
    let mut bad_init = 0;
    recv_buf[0..4].copy_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
    recv_pos = 4;
    proc_pos = 0;
    let mut st_bad = ExternalRecvState {
        recv_pos: &mut recv_pos,
        proc_pos: &mut proc_pos,
        init: &mut bad_init,
        recv_queue: &rq,
        recv_count: &mut recv_count,
        encode_bytes: &eb,
    };
    assert_eq!(
        frame_and_decrypt_external(&recv_buf, &mut st_bad, &mut aligned_out)
            .unwrap_err()
            .error_code,
        ReadErrorCode::InvalidFrame
    );

    // Raw external helper (valid + invalid):
    recv_buf[0..2].copy_from_slice(&16u16.to_le_bytes());
    recv_buf[12..16].copy_from_slice(b"RAW2");
    recv_pos = 16;
    proc_pos = 0;
    assert_eq!(
        frame_raw_external(&recv_buf, &mut recv_pos, &mut proc_pos, &mut aligned_out),
        Ok(Some(16))
    );
    assert_eq!(&aligned_out[12..16], b"RAW2");
    assert_eq!(
        frame_raw_external(&recv_buf, &mut recv_pos, &mut proc_pos, &mut aligned_out),
        Ok(None)
    );
    recv_buf[0..2].copy_from_slice(&0u16.to_le_bytes());
    recv_pos = 16;
    proc_pos = 0;
    assert!(frame_raw_external(&recv_buf, &mut recv_pos, &mut proc_pos, &mut aligned_out).is_err());
}

proptest! {
    #[test]
    fn prop_scalar_and_simd_cipher_are_bit_identical_and_invertible(
        payload in proptest::collection::vec(any::<u8>(), 0..=2048),
        keyword in any::<u8>(),
        opcode in any::<u16>(),
        entity_id in any::<u16>(),
        tick in any::<u32>(),
    ) {
        let total = HEADER_SIZE + payload.len();
        let mut plain_a = vec![0u8; total];
        PacketHeader {
            size: total as u16,
            keyword: 0,
            checksum: 0,
            msg_type: opcode,
            id: entity_id,
            tick: 0,
        }.encode(&mut plain_a).unwrap();
        plain_a[HEADER_SIZE..].copy_from_slice(&payload);
        let mut plain_b = plain_a.clone();

        let mut wire_scalar = vec![0u8; total];
        let mut wire_simd = vec![0u8; total];
        encrypt_packet_scalar(&mut plain_a, &mut wire_scalar, keyword, tick).unwrap();
        encrypt_packet_simd(&mut plain_b, &mut wire_simd, keyword, tick).unwrap();

        prop_assert_eq!(&plain_a, &plain_b);
        prop_assert_eq!(&wire_scalar, &wire_simd);

        let mut dec_scalar = vec![0u8; total];
        let mut dec_simd = vec![0u8; total];
        prop_assert!(decrypt_packet_scalar(&wire_scalar, &mut dec_scalar).unwrap());
        prop_assert!(decrypt_packet_simd(&wire_simd, &mut dec_simd).unwrap());
        prop_assert_eq!(&dec_scalar, &plain_a);
        prop_assert_eq!(&dec_simd, &plain_b);
    }

    #[test]
    fn prop_arbitrary_wire_bytes_never_panic_or_desync_bounds(
        chunks in proptest::collection::vec(proptest::collection::vec(any::<u8>(), 0..=512), 1..=16),
        encode_bytes in any::<[u8; 4]>(),
        raw_mode in any::<bool>(),
    ) {
        let mut sess = ClientNetSession::new_connected();
        for chunk in chunks {
            if sess.recv_pos + chunk.len() > RECV_BUFFER_SIZE {
                sess.refresh_recv_buffer();
            }
            if sess.append_recv(&chunk).is_ok() {
                for _ in 0..64 {
                    let res = if raw_mode {
                        sess.read_raw_message().map(|o| o.is_some())
                    } else {
                        sess.read_message(&encode_bytes).map(|o| o.is_some())
                    };
                    match res {
                        Ok(true) => {
                            prop_assert_eq!(sess.last_message().as_ptr() as usize % 8, 0);
                        }
                        Ok(false) | Err(_) => break,
                    }
                }
            }
            prop_assert!(sess.proc_pos <= sess.recv_pos);
            prop_assert!(sess.recv_pos <= RECV_BUFFER_SIZE);
        }
    }
}
