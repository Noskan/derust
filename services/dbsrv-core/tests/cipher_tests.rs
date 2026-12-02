use dbsrv_core::protocol::cipher::{PacketHeader, decrypt_packet, encrypt_packet};
use dbsrv_core::protocol::framer::PacketFramer;
use dbsrv_core::protocol::{HEADER_SIZE, INITCODE, MAX_MESSAGE_SIZE, MAX_SEND_BUFFER_SIZE, ProtocolError};

#[test]
fn header_round_trip_and_short_buffer_errors() {
    let hdr = PacketHeader {
        size: 128,
        keyword: 42,
        checksum: 0xAA,
        msg_type: 0x0803,
        id: 17,
        client_tick: 0x1234_5678,
    };
    let mut buf = [0u8; HEADER_SIZE];
    hdr.encode(&mut buf).unwrap();
    assert_eq!(PacketHeader::decode(&buf).unwrap(), hdr);

    let mut short = [0u8; HEADER_SIZE - 1];
    assert!(matches!(
        hdr.encode(&mut short),
        Err(ProtocolError::BufferTooSmall {
            needed: 12,
            available: 11
        })
    ));
    assert!(matches!(
        PacketHeader::decode(&short),
        Err(ProtocolError::BufferTooSmall {
            needed: 12,
            available: 11
        })
    ));
}

#[test]
fn encrypt_decrypt_tail_lengths_and_errors() {
    for len in HEADER_SIZE..=(HEADER_SIZE + 11) {
        let mut plain = vec![0u8; len];
        plain[4..6].copy_from_slice(&0x0807u16.to_le_bytes());
        for (i, b) in plain[12..].iter_mut().enumerate() {
            *b = (i as u8).wrapping_mul(37).wrapping_add(5);
        }
        let orig = plain[12..].to_vec();

        let mut wire = vec![0u8; len];
        let written = encrypt_packet(&mut plain, &mut wire, (len * 13) as u8, 99_999).unwrap();
        assert_eq!(written, len);

        let mut out = vec![0u8; len];
        assert!(decrypt_packet(&wire, &mut out).unwrap());
        assert_eq!(&out[12..], &orig[..]);

        // Tampering CheckSum invalidates verification without returning Err (CPSock ErrorCode=1).
        wire[3] ^= 0x01;
        assert!(!decrypt_packet(&wire, &mut out).unwrap());
    }

    let mut too_small = [0u8; 8];
    let mut wire = [0u8; 32];
    assert!(matches!(
        encrypt_packet(&mut too_small, &mut wire, 0, 0),
        Err(ProtocolError::InvalidPacketSize(8))
    ));
    let mut too_big = vec![0u8; MAX_MESSAGE_SIZE + 1];
    assert!(matches!(
        encrypt_packet(&mut too_big, &mut wire, 0, 0),
        Err(ProtocolError::InvalidPacketSize(_))
    ));
    let mut exact = [0u8; HEADER_SIZE];
    let mut short_out = [0u8; HEADER_SIZE - 1];
    assert!(matches!(
        encrypt_packet(&mut exact, &mut short_out, 0, 0),
        Err(ProtocolError::BufferTooSmall { .. })
    ));
    assert!(matches!(
        decrypt_packet(&too_small, &mut wire),
        Err(ProtocolError::InvalidPacketSize(8))
    ));
    assert!(matches!(
        decrypt_packet(&exact, &mut short_out),
        Err(ProtocolError::BufferTooSmall { .. })
    ));
}

#[test]
fn framer_handshake_fragments_compaction_and_growth() {
    let mut f_out = PacketFramer::new();
    f_out.set_max_send_buffer(MAX_SEND_BUFFER_SIZE);
    assert!(!f_out.is_initialized());

    // Queue 45 x 3352B messages (> 128 KiB initial buffer) to test growable send buffer.
    let mut total_queued = 0usize;
    for k in 0..45u8 {
        let mut msg = vec![0u8; 3352];
        msg[4..6].copy_from_slice(&0x0807u16.to_le_bytes());
        msg[12] = k;
        total_queued += f_out.queue_message(&mut msg, k, u32::from(k)).unwrap();
    }
    assert!(f_out.send_capacity() > 131_072);
    let wire_bytes = f_out.pending_send().to_vec();
    assert_eq!(wire_bytes.len(), total_queued);
    f_out.consume_send(1024);
    f_out.compact_send();
    assert_eq!(f_out.pending_send().len(), total_queued - 1024);
    f_out.consume_send(total_queued);
    assert!(f_out.pending_send().is_empty());

    // Empty compact_recv / compact_send branches.
    let mut rx = PacketFramer::new();
    rx.compact_recv();
    rx.compact_send();
    assert!(rx.pop_message().unwrap().is_none());

    // Partial handshake and bad magic error.
    let magic = INITCODE.to_le_bytes();
    rx.push_recv_bytes(&magic[..2]).unwrap();
    assert!(rx.pop_message().unwrap().is_none());
    rx.push_recv_bytes(&magic[2..]).unwrap();
    // Next pop transitions init_done = true even before first full header arrives.
    assert!(rx.pop_message().unwrap().is_none());
    assert!(rx.is_initialized());

    // Bad handshake on fresh framer.
    let mut bad = PacketFramer::default();
    bad.push_recv_bytes(&0xDEAD_BEEFu32.to_le_bytes()).unwrap();
    assert!(matches!(
        bad.pop_message(),
        Err(ProtocolError::InvalidHandshake(0xDEAD_BEEF))
    ));

    // Stream full 45 packets in chunks into rx.
    let mut chunk_pos = 0usize;
    let mut decoded_count = 0usize;
    while chunk_pos < wire_bytes.len() {
        let end = (chunk_pos + 4096).min(wire_bytes.len());
        rx.push_recv_bytes(&wire_bytes[chunk_pos..end]).unwrap();
        chunk_pos = end;
        while let Some((frame, dec)) = rx.pop_message().unwrap() {
            assert!(frame.checksum_ok);
            assert_eq!(dec[12] as usize, decoded_count);
            decoded_count += 1;
        }
    }
    assert_eq!(decoded_count, 45);
}

#[test]
fn framer_overflow_and_corrupt_size_guards() {
    let mut rx = PacketFramer::new();
    rx.mark_initialized();
    let big = vec![0u8; 200_000];
    assert!(matches!(
        rx.push_recv_bytes(&big),
        Err(ProtocolError::RecvBufferFull(_))
    ));

    let mut bad_hdr = [0u8; HEADER_SIZE];
    bad_hdr[0..2].copy_from_slice(&4u16.to_le_bytes());
    rx.push_recv_bytes(&bad_hdr).unwrap();
    assert!(matches!(rx.pop_message(), Err(ProtocolError::InvalidPacketSize(4))));

    let mut tx = PacketFramer::new();
    tx.set_max_send_buffer(131_072);
    let mut oversized = [0u8; 4096];
    let mut small_err = [0u8; 4];
    assert!(matches!(
        tx.queue_message(&mut small_err, 0, 0),
        Err(ProtocolError::InvalidPacketSize(4))
    ));
    // Fill until SendBufferFull.
    let mut filled = false;
    for _ in 0..40 {
        if let Err(ProtocolError::SendBufferFull { .. }) = tx.queue_message(&mut oversized, 1, 1) {
            filled = true;
            break;
        }
    }
    assert!(filled);
}
