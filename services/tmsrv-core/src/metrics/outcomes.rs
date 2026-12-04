//! Lookup table distinguishing non-refusal outcome messages from rejections (`Rejects.cpp::TmMessageIsRefusal`).

const OUTCOME_TABLE_LEN: usize = 488;

#[rustfmt::skip]
const OUTCOME_IDS: &[usize] = &[
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 30, 34, 38, 41, 53, 54, 55,
    56, 67, 68, 69, 70, 76, 89, 99, 101, 126, 127, 128, 129, 135, 136, 137, 138, 139, 140, 141, 143, 146, 148,
    150, 151, 153, 156, 158, 164, 171, 176, 178, 179, 181, 182, 184, 185, 186, 191, 194, 199, 200, 201, 202,
    213, 216, 232, 233, 236, 237, 240, 241, 244, 245, 246, 247, 248, 249, 250, 251, 252, 253, 255, 259, 260,
    262, 263, 264, 267, 268, 269, 272, 285, 292, 299, 300, 301, 302, 303, 304, 305, 308, 310, 316, 322, 325,
    326, 327, 328, 329, 333, 334, 335, 336, 338, 342, 343, 348, 351, 354, 356, 357, 361, 362, 370, 375, 395,
    399, 404, 417, 431, 450, 453, 455, 456, 457, 458, 474, 476, 487, 445, 461,
];

const fn build_outcome_lut() -> [bool; OUTCOME_TABLE_LEN] {
    let mut lut = [false; OUTCOME_TABLE_LEN];
    let mut i = 0;
    while i < OUTCOME_IDS.len() {
        let id = OUTCOME_IDS[i];
        if id < OUTCOME_TABLE_LEN {
            lut[id] = true;
        }
        i += 1;
    }
    lut
}

static OUTCOME_LUT: [bool; OUTCOME_TABLE_LEN] = build_outcome_lut();

/// Returns `true` when client message ID `id` represents a refusal rather than a success/outcome notice.
///
/// ```rust
/// use tmsrv_core::metrics::outcomes::tm_message_is_refusal;
/// assert!(tm_message_is_refusal(113)); // _NN_Not_Enough_Money
/// assert!(!tm_message_is_refusal(53)); // _NN_Level_Up
/// assert!(!tm_message_is_refusal(0));
/// ```
#[must_use]
pub fn tm_message_is_refusal(id: i32) -> bool {
    if id <= 0 {
        return false;
    }
    !OUTCOME_LUT.get(id as usize).copied().unwrap_or(false)
}
