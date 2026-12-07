//! Wave 4 Front 4 (`basedef_loaders` & `basedef_help`) unit and `proptest` suite.

#![forbid(unsafe_code)]

use proptest::prelude::*;
use tmclient_common::basedef_help::{
    ITEMHELP_ENTRY_BYTES, MIXHELP_ENTRY_BYTES, RawItemHelpView, RawMixHelpView, read_item_help_into_raw,
    read_mix_help_into_raw,
};
use tmclient_common::basedef_loaders::{
    MESSAGE_TABLE_BYTES, MIXLIST_NEED_SECTION_BYTES, MIXLIST_RESULT_SECTION_BYTES, apply_initial_item_reprice_raw,
    apply_item_name_stream_raw, apply_item_price_stream_raw, decode_item_list_raw, decode_message_bin_raw,
    decode_mix_list_raw, decode_skill_bin_raw, parse_effect_strings_stream, parse_ui_string_stream, screen_resize,
    week_number_from_unix_secs,
};
use tmclient_common::checksum::get_sum;
use tmclient_common::codecs::{
    EXTRAITEM_RECORD_BYTES, ITEMLIST_ENTRY_BYTES, SPELL_ENTRY_BYTES, decode_item_list_entry, xor_5a_in_place,
};
use tmclient_common::types::{MAX_ITEMLIST, MAX_SPELL_LIST};

fn read_price(raw: &[u8], idx: usize) -> i32 {
    let off = idx * ITEMLIST_ENTRY_BYTES + 128;
    i32::from_le_bytes(raw[off..off + 4].try_into().unwrap())
}

#[test]
fn screen_resize_and_week_number_fix_signedness() {
    assert_eq!(screen_resize(800, 35.0), 35.0);
    assert_eq!(screen_resize(1600, 24.0), 48.0);
    assert_eq!(week_number_from_unix_secs(86_400 * 3), 0);
    // Negative Unix timestamp uses Euclidean floor division rather than unsigned wraparound
    assert_eq!(week_number_from_unix_secs(-1), -4);
}

#[test]
fn mix_list_skill_and_message_loaders_reject_corrupt_inputs() {
    let mut res = vec![1u8; MIXLIST_RESULT_SECTION_BYTES];
    let mut need = vec![1u8; MIXLIST_NEED_SECTION_BYTES];
    assert!(!decode_mix_list_raw(&[0u8; 16], &mut res, &mut need));
    assert!(res.iter().all(|&b| b == 0));
    assert!(!decode_mix_list_raw(&[], &mut [0u8; 4], &mut need));

    let mut valid_mix = vec![0x42u8; MIXLIST_RESULT_SECTION_BYTES + MIXLIST_NEED_SECTION_BYTES];
    valid_mix[MIXLIST_RESULT_SECTION_BYTES] = 0x99;
    assert!(decode_mix_list_raw(&valid_mix, &mut res, &mut need));
    assert_eq!(res[0], 0x42);
    assert_eq!(need[0], 0x99);
    // Trailing extra byte must fail and re-zero buffers
    valid_mix.push(0x01);
    assert!(!decode_mix_list_raw(&valid_mix, &mut res, &mut need));
    assert_eq!(res[0], 0);

    let mut spells_out = vec![0u8; MAX_SPELL_LIST * SPELL_ENTRY_BYTES];
    assert!(!decode_skill_bin_raw(&[0u8; 32], &mut spells_out));
    let mut skill_in = vec![0x5Au8 ^ 0x11; MAX_SPELL_LIST * SPELL_ENTRY_BYTES + 4];
    assert!(decode_skill_bin_raw(&skill_in, &mut spells_out));
    assert_eq!(spells_out[0], 0x11);
    skill_in.truncate(10);

    let mut msg_out = vec![0u8; MESSAGE_TABLE_BYTES];
    assert!(!decode_message_bin_raw(&[0u8; 8], &mut msg_out));
    assert!(!decode_message_bin_raw(&[0u8; MESSAGE_TABLE_BYTES + 4], &mut [0u8; 8]));

    let mut msg_in = vec![0x5Au8; MESSAGE_TABLE_BYTES];
    msg_in[0] = b'O' ^ 0x5A;
    msg_in[1] = b'K' ^ 0x5A;
    let csum = get_sum(&msg_in);
    let mut file_buf = msg_in.clone();
    file_buf.extend_from_slice(&csum.to_le_bytes());
    assert!(decode_message_bin_raw(&file_buf, &mut msg_out));
    assert_eq!(&msg_out[..2], b"OK");

    // Bad checksum must reject and clear
    let last = file_buf.len() - 1;
    file_buf[last] ^= 0xFF;
    assert!(!decode_message_bin_raw(&file_buf, &mut msg_out));
    assert_eq!(msg_out[0], 0);
}

#[test]
fn item_list_extra_price_and_name_streams_roundtrip() {
    let mut raw_file = vec![0x5Au8; MAX_ITEMLIST * ITEMLIST_ENTRY_BYTES + 4];
    let mut extra = vec![0u8; EXTRAITEM_RECORD_BYTES * 2];
    extra[0..2].copy_from_slice(&15i16.to_le_bytes());
    extra[2..8].copy_from_slice(b"Espada");
    // Out-of-bounds negative index in ExtraItem.bin is safely ignored
    extra[EXTRAITEM_RECORD_BYTES..EXTRAITEM_RECORD_BYTES + 2].copy_from_slice(&(-5i16).to_le_bytes());

    let mut out = vec![0u8; MAX_ITEMLIST * ITEMLIST_ENTRY_BYTES];
    assert!(!decode_item_list_raw(&[0u8; 10], None, &mut out));
    assert!(decode_item_list_raw(&raw_file, Some(&extra), &mut out));
    raw_file.clear();

    let e15 = decode_item_list_entry(
        out[15 * ITEMLIST_ENTRY_BYTES..16 * ITEMLIST_ENTRY_BYTES]
            .try_into()
            .unwrap(),
    );
    assert_eq!(&e15.name[..6], b"Espada");

    apply_initial_item_reprice_raw(&mut out);
    assert_eq!(read_price(&out, 412), 4_000_000);
    assert_eq!(read_price(&out, 413), 8_000_000);
    assert_eq!(read_price(&out, 419), 400_000);
    assert_eq!(read_price(&out, 420), 800_000);

    let mut price_stream = Vec::new();
    price_stream.extend_from_slice(&412i32.to_le_bytes());
    price_stream.extend_from_slice(&9_999_999i32.to_le_bytes());
    price_stream.extend_from_slice(&99999i32.to_le_bytes()); // OOB ignored
    price_stream.extend_from_slice(&123i32.to_le_bytes());
    price_stream.extend_from_slice(&0i32.to_le_bytes()); // 0 sentinel stops
    price_stream.extend_from_slice(&0i32.to_le_bytes());
    assert_eq!(apply_item_price_stream_raw(&price_stream, &mut out), 1);
    assert_eq!(read_price(&out, 412), 9_999_999);

    let mut name_rec = [0u8; 68];
    name_rec[0..4].copy_from_slice(&20i32.to_le_bytes());
    let mut encoded = [0u8; 64];
    for (n, dst) in encoded.iter_mut().enumerate().take(62) {
        *dst = b"Armadura".get(n).copied().unwrap_or(0).wrapping_add(n as u8);
    }
    name_rec[4..68].copy_from_slice(&encoded);
    let mut name_stream = name_rec.to_vec();
    let mut bad_rec = [0u8; 68];
    bad_rec[0..4].copy_from_slice(&(-1i32).to_le_bytes());
    name_stream.extend_from_slice(&bad_rec);
    assert_eq!(apply_item_name_stream_raw(&name_stream, &mut out), 1);
    assert_eq!(
        &out[20 * ITEMLIST_ENTRY_BYTES..20 * ITEMLIST_ENTRY_BYTES + 8],
        b"Armadura"
    );
    let mut tmp_xor = [1u8, 2, 3];
    xor_5a_in_place(&mut tmp_xor);
}

#[test]
fn effect_strings_ui_strings_and_long_line_help_parsers() {
    let mut eff = [[0u8; 24]; 3];
    assert_eq!(parse_effect_strings_stream(b"A", true, &mut [[0u8; 24]; 1]), 0);
    let n = parse_effect_strings_stream(b"  ABCDEFGHIJKLMNOPQRSTUVWXYZ_LONG   FORCA  EXTRA ", true, &mut eff);
    assert_eq!(n, 2);
    assert_eq!(eff[0][0], 0);
    assert_eq!(&eff[1][..23], b"ABCDEFGHIJKLMNOPQRSTUVW");
    assert_eq!(&eff[2][..5], b"FORCA");

    let mut ui = [[0u8; 64]; 5];
    let text = b"\r\n  +1   Confirmar\r\n-2 Negativo\nabc SemNumero\n3 \n4 Muito_Longo_Token_Ok\n99 Fora\n";
    assert_eq!(parse_ui_string_stream(text, &mut ui), 2);
    assert_eq!(&ui[1][..9], b"Confirmar");
    assert_eq!(&ui[4][..20], b"Muito_Longo_Token_Ok");

    // Verify >255-byte help line does NOT desynchronize subsequent 10-line block!
    let long_tail = "X".repeat(320);
    let ih_stream = format!(
        "1\nFF112233 {long_tail}\n2\n3\n4\n5\n6\n7\n8\n9\n2\nFF445566 Bloco2_Intacto\n2\n3\n4\n5\n6\n7\n8\n9\n"
    );
    let mut ih_raw = vec![0u8; 4 * ITEMHELP_ENTRY_BYTES];
    assert_eq!(read_item_help_into_raw(ih_stream.as_bytes(), &mut ih_raw, 4), 2);
    let ih_v = RawItemHelpView::new(&ih_raw);
    assert_eq!(ih_v.color_at(1, 0), 0xFF11_2233);
    assert_eq!(ih_v.color_at(2, 0), 0xFF44_5566);
    assert_eq!(ih_v.help_slice(2, 0), b"Bloco2_Intacto");
    assert_eq!(ih_v.color_at(2, 99), 0);
    assert!(ih_v.help_slice(999, 0).is_empty());

    let mh_stream = format!(
        "Receita_A 1 77\nFFAABBCC {long_tail}\n2\n3\n4\n5\n6\n7\n8\n9\nInvalidoHeader\n1\n2\n3\n4\n5\n6\n7\n8\n9\n"
    );
    let mut mh_raw = vec![0u8; 3 * MIXHELP_ENTRY_BYTES];
    assert_eq!(read_mix_help_into_raw(mh_stream.as_bytes(), &mut mh_raw, 3), 2);
    let mh_v = RawMixHelpView::new(&mh_raw);
    assert_eq!(mh_v.icon_at(1), 77);
    assert_eq!(mh_v.name_slice(1), b"Receita_A");
    assert_eq!(mh_v.color_at(1, 0), 0xFFAA_BBCC);
    assert_eq!(mh_v.icon_at(999), 0);
}

proptest! {
    #[test]
    fn fuzz_loaders_never_panic(data in proptest::collection::vec(any::<u8>(), 0..512)) {
        let mut ui = [[0u8; 64]; 8];
        let _ = parse_ui_string_stream(&data, &mut ui);
        let mut eff = [[0u8; 24]; 8];
        let _ = parse_effect_strings_stream(&data, false, &mut eff);
        let mut ih = vec![0u8; 4 * ITEMHELP_ENTRY_BYTES];
        let _ = read_item_help_into_raw(&data, &mut ih, 4);
        let mut mh = vec![0u8; 4 * MIXHELP_ENTRY_BYTES];
        let _ = read_mix_help_into_raw(&data, &mut mh, 4);
    }
}
