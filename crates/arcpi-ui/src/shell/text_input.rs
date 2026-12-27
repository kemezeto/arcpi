//! `ArcPiShell` IME / 文本输入处理器实现（自 `shell.rs` 纯结构拆分）。

use super::*;

impl crate::input::TextFieldHost for ArcPiShell {
    fn clear_text_menu(&mut self) {
        self.text_menu = None;
    }

    fn focus_text_field(&mut self, focus_idx: usize) {
        self.focus_profile_field(focus_idx);
    }

    fn active_text_field_mut(&mut self) -> Option<&mut TextFieldState> {
        ArcPiShell::active_text_field_mut(self)
    }

    fn open_text_menu(&mut self, x: f32, y: f32) {
        self.text_menu = Some((x, y));
    }
}

impl EntityInputHandler for ArcPiShell {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let field = self.active_text_field()?;
        let (text, actual) = field.text_for_range(range);
        *adjusted_range = Some(actual);
        Some(text)
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let field = self.active_text_field()?;
        let (range, reversed) = field.selection_utf16();
        Some(UTF16Selection { range, reversed })
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.active_text_field()?.marked_range_utf16()
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.fm.right_terminal_focused
            && self.fm.right_panel.open
            && self.fm.right_panel.active_mode() == RightPanelMode::Terminal
        {
            if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                if !tab.term_ime_preedit.is_empty() {
                    tab.term_ime_preedit.clear();
                    cx.notify();
                    return;
                }
            }
        }
        if let Some(field) = self.active_text_field_mut() {
            field.unmark_text();
            cx.notify();
        }
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pty_focused = self.fm.right_terminal_focused
            && self.fm.right_panel.open
            && self.fm.right_panel.active_mode() == RightPanelMode::Terminal
            && self
                .fm
                .right_panel
                .active_tab()
                .is_some_and(|tab| tab.term_snapshot.is_some());
        if pty_focused {
            if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                tab.term_ime_preedit.clear();
            }
            if !text.is_empty() {
                self.send_right_terminal_bytes(text.as_bytes(), cx);
            } else {
                cx.notify();
            }
            return;
        }
        if let Some(field) = self.active_text_field_mut() {
            field.replace_text_in_range(range, text);
            cx.notify();
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        new_text: &str,
        new_selected_range: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pty_focused = self.fm.right_terminal_focused
            && self.fm.right_panel.open
            && self.fm.right_panel.active_mode() == RightPanelMode::Terminal
            && self
                .fm
                .right_panel
                .active_tab()
                .is_some_and(|tab| tab.term_snapshot.is_some());
        if pty_focused {
            if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                tab.term_ime_preedit = new_text.to_owned();
            }
            cx.notify();
            return;
        }
        if let Some(field) = self.active_text_field_mut() {
            field.replace_and_mark_text_in_range(range, new_text, new_selected_range);
            cx.notify();
        }
    }

    fn bounds_for_range(
        &mut self,
        _range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        if self.fm.right_terminal_focused
            && self.fm.right_panel.open
            && self.fm.right_panel.active_mode() == RightPanelMode::Terminal
        {
            if let Some(tab) = self.fm.right_panel.active_tab() {
                if let Some(snap) = tab.term_snapshot.as_ref() {
                    let (ox, oy) = self
                        .right_terminal_origins
                        .borrow()
                        .get(&crate::shell::terminal_runtime_id(tab.id, tab.term_pane_id))
                        .map(|c| c.get())
                        .unwrap_or(tab.term_canvas_origin);
                    let (cw, ch) = self
                        .right_terminal_cells
                        .borrow()
                        .get(&crate::shell::terminal_runtime_id(tab.id, tab.term_pane_id))
                        .map(|c| c.get())
                        .unwrap_or(tab.term_cell_size);
                    let cx_px =
                        ox + crate::right_panel::terminal_pty::PAD_X + snap.cursor_col as f32 * cw;
                    let view = crate::right_panel::terminal_canvas::build_terminal_view(
                        snap,
                        &tab.term_folded_blocks,
                    );
                    let display_row =
                        crate::right_panel::terminal_canvas::view_display_row_of_snapshot(
                            &view,
                            snap.cursor_row as usize,
                        )
                        .unwrap_or(snap.cursor_row as usize);
                    let cy_px =
                        oy + crate::right_panel::terminal_pty::PAD_Y + display_row as f32 * ch;
                    return Some(Bounds::new(
                        point(px(cx_px), px(cy_px)),
                        size(px(cw.max(1.0)), px(ch.max(16.0))),
                    ));
                }
            }
        }
        if let Some([x, y, w, h]) = self.active_text_field().and_then(|f| f.ime_bounds()) {
            return Some(Bounds::new(
                point(px(x), px(y)),
                size(px(w.max(1.0)), px(h.max(16.0))),
            ));
        }
        Some(Bounds::new(
            element_bounds.origin,
            size(px(1.0), element_bounds.size.height.max(px(18.0))),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let field = self.active_text_field()?;
        let byte = field
            .byte_at_point(window, f32::from(point.x), f32::from(point.y))
            .unwrap_or(field.cursor);
        Some(utf8_to_utf16_offset(&field.value, byte))
    }

    fn accepts_text_input(&self, _window: &mut Window, _cx: &mut Context<Self>) -> bool {
        self.active_text_field().is_some()
    }
}
