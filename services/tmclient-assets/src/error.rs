//! Typed error domain for `tmclient-assets` binary and textual asset parsers.
//!
//! Every visual asset loader in `tmclient-assets` returns `Result<T, AssetError>`
//! rather than panicking, truncating allocations to negative sizes, or reading past
//! slice boundaries.

use core::fmt;

/// Structured failure reasons produced while decoding WYD visual asset files.
///
/// # Examples
///
/// ```
/// use tmclient_assets::error::AssetError;
///
/// let err = AssetError::Truncated { context: "wyt header", needed: 22, available: 4 };
/// assert!(err.to_string().contains("wyt header"));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AssetError {
    /// Input buffer ended before the required byte count could be read.
    Truncated {
        /// Parser stage or field name where truncation occurred.
        context: &'static str,
        /// Minimum number of bytes required at this point.
        needed: usize,
        /// Actual bytes remaining in the input buffer.
        available: usize,
    },
    /// File magic or header invariant did not match the expected asset format.
    InvalidHeader {
        /// Human-readable description of the violated header constraint.
        reason: &'static str,
    },
    /// Mesh vertex stride was zero, misaligned, or too small to hold XYZ coordinates.
    InvalidVertexStride {
        /// Reported byte stride per vertex.
        stride: u32,
    },
    /// Attribute range count in a `.msa` mesh was zero or exceeded `MAX_MSA_ATTRIBUTES` (`32`).
    AttributeCountOverflow {
        /// Reported attribute count in the binary header.
        count: u32,
    },
    /// Bone palette count in a `.msh` skin mesh exceeded `MAX_SKIN_PALETTE` (`40`).
    PaletteCountOverflow {
        /// Reported bone palette count in the binary header.
        count: u32,
    },
    /// Face bone-influence count in a `.msh` skin mesh was outside `1..=4`.
    InvalidFaceInfluence {
        /// Reported vertex influence count.
        influence: u32,
    },
    /// Encrypted `object.bin` checksum did not match the 32-bit wrapping trailer.
    ChecksumMismatch {
        /// Computed wrapping 32-bit signed-remainder checksum.
        computed: i32,
        /// Trailer checksum stored at byte `1,048,576`.
        expected: i32,
    },
    /// Binary UI layout (`ReadRCBin`) encountered an unsupported `CONTROL_TYPE` tag.
    UnsupportedControlType {
        /// Raw `CONTROL_TYPE` 32-bit integer tag.
        control_type: i32,
        /// Byte offset in the `.bin` resource stream where the tag appeared.
        offset: usize,
    },
    /// Textual table (`UITextureSetList.txt`, `BoneAni4.txt`) contained malformed syntax.
    SyntaxError {
        /// Table parser context.
        context: &'static str,
        /// 1-based line number where parsing failed.
        line: usize,
    },
}

impl fmt::Display for AssetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated {
                context,
                needed,
                available,
            } => write!(
                f,
                "truncated asset buffer in {context}: needed {needed} bytes, got {available}"
            ),
            Self::InvalidHeader { reason } => write!(f, "invalid asset header: {reason}"),
            Self::InvalidVertexStride { stride } => {
                write!(f, "invalid vertex stride: {stride} bytes")
            }
            Self::AttributeCountOverflow { count } => {
                write!(f, "attribute range count {count} outside 1..=32")
            }
            Self::PaletteCountOverflow { count } => {
                write!(f, "skin bone palette count {count} exceeds maximum 40")
            }
            Self::InvalidFaceInfluence { influence } => {
                write!(f, "skin face influence {influence} outside 1..=4")
            }
            Self::ChecksumMismatch { computed, expected } => write!(
                f,
                "object.bin checksum mismatch: computed {computed}, expected {expected}"
            ),
            Self::UnsupportedControlType { control_type, offset } => {
                write!(f, "unsupported UI control type {control_type} at byte offset {offset}")
            }
            Self::SyntaxError { context, line } => {
                write!(f, "syntax error in {context} at line {line}")
            }
        }
    }
}

impl std::error::Error for AssetError {}
