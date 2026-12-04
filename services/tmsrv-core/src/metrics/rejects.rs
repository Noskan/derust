//! Bounded per-handler/global rejection counters (`w2_tmsrv_rejects_total{handler,motivo}`).

use std::collections::HashMap;
use std::fmt::Write as _;
use std::hash::{BuildHasherDefault, Hasher};

#[derive(Default)]
struct FnvHasher(u64);

impl Hasher for FnvHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.0 ^ 0xcbf2_9ce4_8422_2325
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut h = self.0 ^ 0xcbf2_9ce4_8422_2325;
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        self.0 = h;
    }
}

type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<FnvHasher>>;

use super::handlers::tm_handler_name;
use super::messages::tm_message_name;
use super::outcomes::tm_message_is_refusal;

/// Global maximum unique `(handler, motivo)` series before collapsing overflow into `"outro"`.
pub const W2_REJECT_SLOTS: usize = 512;
/// Per-handler maximum unique `motivo` values before collapsing overflow into `"outro"`.
pub const W2_REJECT_PER_HANDLER: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct MotivoKey {
    bytes: [u8; 39],
    len: u8,
}

impl MotivoKey {
    fn from_raw(raw: &str) -> Self {
        let mut bytes = [0u8; 39];
        let mut n = 0usize;
        for &b in raw.as_bytes() {
            if n >= 39 {
                break;
            }
            let ok = b.is_ascii_alphanumeric() || b == b'_';
            bytes[n] = if ok { b } else { b'_' };
            n += 1;
        }
        if n == 0 {
            bytes[0] = b'_';
            n = 1;
        }
        Self { bytes, len: n as u8 }
    }

    fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len as usize]).unwrap_or("_")
    }
}

#[derive(Debug, Clone, Copy)]
struct RejectSlot {
    handler: &'static str,
    motivo: MotivoKey,
    value: u64,
}

/// Owned, lock-free rejection series collector with O(1) lookup (`Rejects.cpp`).
///
/// ```rust
/// use tmsrv_core::metrics::rejects::TmRejects;
/// let mut r = TmRejects::new();
/// r.record_motivo(0x0272, "Cant_Drop_Here");
/// assert_eq!(r.count("DropItem", Some("Cant_Drop_Here")), 1);
/// ```
#[derive(Debug, Clone)]
pub struct TmRejects {
    slots: Vec<RejectSlot>,
    index: FastMap<(&'static str, MotivoKey), usize>,
    per_handler: FastMap<&'static str, usize>,
    active_scope: Option<(usize, u16)>,
    scope_counted: bool,
}

impl Default for TmRejects {
    fn default() -> Self {
        Self::new()
    }
}

impl TmRejects {
    /// Creates an empty rejection counter table (preallocated for zero hot-loop growth).
    #[must_use]
    pub fn new() -> Self {
        Self {
            slots: Vec::with_capacity(W2_REJECT_SLOTS),
            index: FastMap::with_capacity_and_hasher(W2_REJECT_SLOTS, BuildHasherDefault::default()),
            per_handler: FastMap::with_capacity_and_hasher(64, BuildHasherDefault::default()),
            active_scope: None,
            scope_counted: false,
        }
    }

    /// Resets all recorded rejection series while preserving capacity.
    pub fn reset(&mut self) {
        self.slots.clear();
        self.index.clear();
        self.per_handler.clear();
        self.active_scope = None;
        self.scope_counted = false;
    }

    /// Opens a request-scoped rejection tracker matching `TmRejectScope` (`Rejects.cpp:212-225`).
    pub fn push_scope(&mut self, conn: usize, opcode: u16, is_client: bool) -> (Option<(usize, u16)>, bool) {
        let saved = (self.active_scope, self.scope_counted);
        self.active_scope = (is_client && conn > 0 && conn < crate::tables::MAX_USER).then_some((conn, opcode));
        self.scope_counted = false;
        saved
    }

    /// Restores the outer request-scoped rejection tracker (`~TmRejectScope`).
    pub fn pop_scope(&mut self, saved: (Option<(usize, u16)>, bool)) {
        (self.active_scope, self.scope_counted) = saved;
    }

    /// Records at most one named refusal reason inside the active client handler scope (`TmReject`).
    pub fn record_scoped_motivo(&mut self, raw_motivo: &str) {
        let Some((_, opcode)) = self.active_scope else {
            return;
        };
        if self.scope_counted {
            return;
        }
        self.scope_counted = true;
        self.record_motivo(opcode, raw_motivo);
    }

    /// Records a language-table refusal message by exact `Language.txt` ID inside matching scope.
    pub fn record_scoped_lang_id(&mut self, conn: usize, msg_id: i32) {
        let Some((sc_conn, opcode)) = self.active_scope else {
            return;
        };
        if self.scope_counted || conn != sc_conn {
            return;
        }
        if self.record_message_id(opcode, msg_id) {
            self.scope_counted = true;
        }
    }

    /// Records a language-table refusal message sent to `conn` if inside matching scope (`TmRejectMessage`).
    pub fn record_scoped_lang_bytes(
        &mut self,
        conn: usize,
        msg: &[u8],
        lang: &crate::loaders::language::LanguageTable,
    ) {
        let Some((sc_conn, opcode)) = self.active_scope else {
            return;
        };
        if self.scope_counted || conn != sc_conn {
            return;
        }
        if let Some(id) = lang.find_id(msg)
            && self.record_message_id(opcode, id)
        {
            self.scope_counted = true;
        }
    }

    /// Resolves `handler` label for `opcode` (`"sem_handler"` for unmapped client opcodes).
    #[must_use]
    #[inline]
    pub fn handler_label(opcode: u16) -> &'static str {
        tm_handler_name(opcode).unwrap_or("sem_handler")
    }

    /// Records one rejection under `opcode`'s handler with a sanitized `motivo`.
    pub fn record_motivo(&mut self, opcode: u16, raw_motivo: &str) {
        let handler = Self::handler_label(opcode);
        let key = MotivoKey::from_raw(raw_motivo);
        self.record_pair(handler, key);
    }

    /// Records a `_NN_` language message ID if `tm_message_is_refusal(msg_id)` holds.
    ///
    /// Returns `true` if a refusal series was incremented.
    pub fn record_message_id(&mut self, opcode: u16, msg_id: i32) -> bool {
        if !tm_message_is_refusal(msg_id) {
            return false;
        }
        let handler = Self::handler_label(opcode);
        if let Some(name) = tm_message_name(msg_id) {
            self.record_pair(handler, MotivoKey::from_raw(name));
        } else {
            let mut buf = [0u8; 20];
            let formatted = format_msg_id(msg_id, &mut buf);
            self.record_pair(handler, MotivoKey::from_raw(formatted));
        }
        true
    }

    fn record_pair(&mut self, mut handler: &'static str, mut motivo: MotivoKey) {
        if let Some(&slot_idx) = self.index.get(&(handler, motivo)) {
            self.slots[slot_idx].value += 1;
            return;
        }
        let used = self.slots.len();
        let per = self.per_handler.get(handler).copied().unwrap_or(0);
        if per >= W2_REJECT_PER_HANDLER - 1 || used >= W2_REJECT_SLOTS - 2 {
            if used >= W2_REJECT_SLOTS - 1 {
                handler = "outro";
            }
            motivo = MotivoKey::from_raw("outro");
            if let Some(&slot_idx) = self.index.get(&(handler, motivo)) {
                self.slots[slot_idx].value += 1;
                return;
            }
        }
        if self.slots.len() >= W2_REJECT_SLOTS {
            return;
        }
        let slot_idx = self.slots.len();
        self.slots.push(RejectSlot {
            handler,
            motivo,
            value: 1,
        });
        self.index.insert((handler, motivo), slot_idx);
        *self.per_handler.entry(handler).or_insert(0) += 1;
    }

    /// Renders `w2_tmsrv_rejects_total{handler,motivo}` into `out` matching `TmRejectsRender`.
    pub fn render_into(&self, out: &mut String) {
        out.clear();
        out.push_str(
            "# HELP w2_tmsrv_rejects_total Pedidos de cliente recusados por um handler (mensagem de recusa ou saída sem efeito).\n\
             # TYPE w2_tmsrv_rejects_total counter\n",
        );
        for slot in &self.slots {
            let _ = writeln!(
                out,
                "w2_tmsrv_rejects_total{{handler=\"{}\",motivo=\"{}\"}} {}",
                slot.handler,
                slot.motivo.as_str(),
                slot.value
            );
        }
    }

    /// Queries total recorded count for `handler` (or a specific `(handler, motivo)` series).
    #[must_use]
    pub fn count(&self, handler: &str, motivo: Option<&str>) -> u64 {
        match motivo {
            Some(m) => {
                let mut clean = String::with_capacity(39);
                clean.push_str(MotivoKey::from_raw(m).as_str());
                self.slots
                    .iter()
                    .filter(|s| s.handler == handler && s.motivo.as_str() == clean)
                    .map(|s| s.value)
                    .sum()
            }
            None => self
                .slots
                .iter()
                .filter(|s| s.handler == handler)
                .map(|s| s.value)
                .sum(),
        }
    }
}

fn format_msg_id(id: i32, buf: &mut [u8; 20]) -> &str {
    let text = format!("msg_{id}");
    let n = text.len().min(buf.len());
    buf[..n].copy_from_slice(&text.as_bytes()[..n]);
    std::str::from_utf8(&buf[..n]).unwrap_or("msg_0")
}
