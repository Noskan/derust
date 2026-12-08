//! Pure Safe Rust scrollable `SListBox` ring/window model replacing
//! `SControl_List.cpp::SListBox::{AddItem, AddWrappedText, DeleteItem, GetItem}`.
//!
//! Fixes **Latent Bug #3**:
//! - Eliminates dangling tail pointers left behind by `SListBox::DeleteItem(SListBoxItem*)`.
//! - Eliminates unchecked null `m_pScrollBar->SetMaxValue(...)` dereferences when
//!   `m_cScrollBar != 0` and `m_pScrollBar == nullptr`.

use std::collections::VecDeque;

use tmclient_common::strings::wrap_chat_text_into;

use crate::text_format::{copy_cstr, cstr_slice};

/// Single row stored inside [`ListBoxModel`], unified across standard text items,
/// party member entries (`SListBoxPartyItem`), and server channel entries (`SListBoxServerItem`).
#[derive(Clone, Debug)]
pub struct ListBoxItemData {
    pub text: [u8; 256],
    pub color: u32,
    pub timestamp: u32,
    pub visible: i32,
    pub select_enable: i32,
    pub party_state: i32,
    pub char_id: u32,
    pub server_current: i32,
}

impl Default for ListBoxItemData {
    fn default() -> Self {
        Self {
            text: [0; 256],
            color: 0xFFFF_FFFF,
            timestamp: 0,
            visible: 1,
            select_enable: 1,
            party_state: 0,
            char_id: 0,
            server_current: 0,
        }
    }
}

impl ListBoxItemData {
    /// Creates a standard text item with NUL-terminated `text` and `color`.
    #[must_use]
    pub fn new_text(text: &[u8], color: u32) -> Self {
        let mut item = Self {
            color,
            ..Self::default()
        };
        copy_cstr(&mut item.text, text);
        item
    }

    /// Returns the item's NUL-terminated text bytes.
    #[must_use]
    pub fn text_bytes(&self) -> &[u8] {
        cstr_slice(&self.text)
    }
}

/// Safe bounded scrollable list model mirroring `SListBox` scroll & eviction semantics
/// with an `O(1)` ring-buffer [`VecDeque`] eliminating `O(N)` pointer/buffer shifts on eviction.
#[derive(Clone, Debug)]
pub struct ListBoxModel {
    pub items: VecDeque<ListBoxItemData>,
    pub max_count: i32,
    pub visible_count: i32,
    pub start_item_index: i32,
    pub editable: i32,
    pub set_time: u32,
    pub has_scrollbar: bool,
    pub scroll_max: i32,
    pub scroll_cur: i32,
}

impl Default for ListBoxModel {
    fn default() -> Self {
        Self::new(64, 10, true)
    }
}

impl ListBoxModel {
    /// Creates an empty [`ListBoxModel`] with bounded `max_count` and `visible_count`.
    #[must_use]
    pub fn new(max_count: i32, visible_count: i32, has_scrollbar: bool) -> Self {
        let cap = max_count.max(1) as usize;
        Self {
            items: VecDeque::with_capacity(cap),
            max_count: max_count.max(1),
            visible_count: visible_count.max(1),
            start_item_index: 0,
            editable: 0,
            set_time: 0,
            has_scrollbar,
            scroll_max: 0,
            scroll_cur: 0,
        }
    }

    /// Removes all items and resets scroll offsets.
    pub fn clear_all(&mut self) {
        self.items.clear();
        self.start_item_index = 0;
        self.scroll_max = 0;
        self.scroll_cur = 0;
    }

    /// Current item count as `i32`.
    #[must_use]
    #[inline]
    pub fn num_items(&self) -> i32 {
        self.items.len() as i32
    }

    /// Appends `item`, evicting index `0` when `num_items >= max_count - editable` and
    /// updating bottom-sticky scroll positions identically to `SListBox::AddItem`.
    ///
    /// # Examples
    ///
    /// ```
    /// use tmclient_ui::listbox_model::{ListBoxItemData, ListBoxModel};
    /// let mut lb = ListBoxModel::new(3, 2, true);
    /// for b in [b"a".as_slice(), b"b", b"c", b"d"] {
    ///     lb.add_item(ListBoxItemData::new_text(b, 0xFFFF_FFFF), 123);
    /// }
    /// assert_eq!(lb.num_items(), 3);
    /// assert_eq!(lb.items[0].text_bytes(), b"b");
    /// assert_eq!(lb.items[2].text_bytes(), b"d");
    /// ```
    pub fn add_item(&mut self, mut item: ListBoxItemData, clock_ms: u32) -> i32 {
        let num = self.num_items();
        let at_bottom =
            (num <= self.visible_count) || (self.start_item_index >= self.editable + num - self.visible_count);
        let cap_limit = (self.max_count - self.editable).max(1);

        if num >= cap_limit {
            let _ = self.items.pop_front();
            if self.set_time != 0 {
                item.timestamp = clock_ms;
                item.visible = 1;
            }
            self.items.push_back(item);
            let new_num = self.num_items();

            if self.has_scrollbar {
                if at_bottom && new_num >= self.visible_count {
                    let bottom = self.editable + new_num - self.visible_count;
                    self.start_item_index = bottom;
                    self.scroll_max = new_num;
                    self.scroll_cur = bottom;
                } else if !at_bottom && self.start_item_index > 0 {
                    self.start_item_index -= 1;
                    self.scroll_cur = self.start_item_index;
                }
            }
            return 1;
        }

        if self.set_time != 0 {
            item.timestamp = clock_ms;
        }
        self.items.push_back(item);
        let new_num = self.num_items();

        if self.has_scrollbar {
            self.scroll_max = new_num;
            if at_bottom && new_num >= self.visible_count {
                let bottom = self.editable + new_num - self.visible_count;
                self.start_item_index = bottom;
                self.scroll_max = new_num;
                self.scroll_cur = bottom;
            }
        }
        1
    }

    /// Word-wraps `text` into up to 4 lines of `max_line_len` bytes via `tmclient-common`
    /// and inserts each line into the list.
    pub fn add_wrapped_text(&mut self, text: &[u8], color: u32, max_line_len: usize, clock_ms: u32) -> i32 {
        let mut lines = [[0_u8; 128]; 4];
        let count = wrap_chat_text_into(cstr_slice(text), max_line_len, &mut lines);
        for line in lines.iter().take(count) {
            self.add_item(ListBoxItemData::new_text(line, color), clock_ms);
        }
        count as i32
    }

    /// Deletes the item at `index`, safely clamping bounds and updating `scroll_max`
    /// without leaving dangling tail entries or dereferencing a missing scrollbar.
    pub fn delete_item(&mut self, index: i32) -> i32 {
        if index < 0 || index >= self.num_items() {
            return 0;
        }
        self.items.remove(index as usize);
        if self.has_scrollbar {
            self.scroll_max = self.num_items();
        }
        1
    }

    /// Gets an immutable reference to the item at `index` if in bounds.
    #[must_use]
    pub fn get(&self, index: i32) -> Option<&ListBoxItemData> {
        if index < 0 {
            None
        } else {
            self.items.get(index as usize)
        }
    }
}
