//! The plain edit remains the fast path. Only a formatted Markdown tab loads
//! the Windows RichEdit library and only after a lossless text round-trip.
use crate::{app::App, rich, win::*};
impl App {
    pub fn rich_paint(&self, h: H, src: &str) -> bool {
        let p = &self.prefs;
        rich::style(
            h,
            src,
            rich::Style {
                face: &p.face,
                size: ((p.size * 20 * p.zoom as i32 + 50) / 100).max(20),
                bold: p.bold,
                italic: p.italic,
                fg: self.fg,
                bg: self.edit_color,
                dark: self.dark,
            },
        )
    }
    pub fn style_control(&self, h: H) {
        if !crate::events::composing(h) && rich::is_plain(h) {
            self.rich_paint(h, "");
        } else if !crate::events::composing(h) && rich::is_formatted(h) {
            if let Some(s) = rich::read(h) {
                self.rich_paint(h, &s);
            }
        }
    }
    pub fn editor_control(&mut self, i: usize, style: u32, prepared: Option<&[u16]>) -> Option<H> {
        let t = &self.docs.tabs[i];
        // An extension is a save-dialog hint, never permission to hide source.
        // Only an explicit per-tab choice (including a restored one) starts RichEdit.
        let visual = t.markdown == 2 && self.prefs.formatting;
        // Start at the final document width so SetWindowText doesn't lay out
        // a large wrapped file in a throwaway 600-pixel-wide viewport first.
        let rect = self.editor_rect().map_or(
            Rc {
                l: 0,
                t: 0,
                r: 600,
                b: 350,
            },
            |r| Rc {
                l: r.left,
                t: r.top,
                r: r.right,
                b: r.bottom,
            },
        );
        if visual && t.text.len() <= rich::LIMIT && rich::available() {
            let h = create(0, rich::CLASS, "", style, rect, self.h, 100);
            if !h.is_null() {
                crate::events::hook_editor(h, self.h);
                dark_control(h, self.dark);
                send(h, WM_SETFONT, self.font as _, 0);
                self.margins(h);
                if rich::init(h, &t.text)
                    && self.rich_paint(h, &t.text)
                    && rich::read(h).as_deref() == Some(t.text.as_str())
                {
                    return Some(h);
                }
                unsafe {
                    DestroyWindow(h);
                }
            }
        }
        if !visual && rich::should_stream(&t.text, self.prefs.wrap) && rich::available() {
            let h = create(0, rich::CLASS, "", style, rect, self.h, 100);
            if !h.is_null() {
                dark_control(h, self.dark);
                send(h, WM_SETFONT, self.font as _, 0);
                self.margins(h);
                let owned;
                let native = if let Some(prepared) = prepared {
                    prepared
                } else {
                    owned = wide(&t.text);
                    &owned
                };
                if rich::start_plain(h) && self.rich_paint(h, "") && rich::stream_plain(h, native, &t.text) {
                    crate::events::hook_editor(h, self.h);
                    return Some(h);
                }
                unsafe { DestroyWindow(h); }
            }
        }

        let h = create(0, "EDIT", "", style, rect, self.h, 100);
        if h.is_null() {
            error(
                self.h,
                self.tr("Не удалось создать редактор.", "Cannot create editor."),
            );
            return None;
        }
        crate::events::hook_editor(h, self.h);
        dark_control(h, self.dark);
        send(h, WM_SETFONT, self.font as _, 0);
        self.margins(h);
        send(h, EM_LIMITTEXT, 0x7fff_fffe, 0);
        let filled = if t.text.is_empty() {
            true
        } else {
            let owned;
            let native = if let Some(prepared) = prepared {
                prepared
            } else {
                owned = wide(&t.text);
                &owned
            };
            // Source was validated before the NUL terminator was appended.
            // Keep the native text-length check: no silently truncated documents.
            unsafe {
                SetWindowTextW(h, native.as_ptr()) != 0
                    && GetWindowTextLengthW(h) as usize == native.len() - 1
            }
        };
        if !filled {
            unsafe {
                DestroyWindow(h);
            }
            error(
                self.h,
                self.tr(
                    "Не удалось полностью загрузить текст. Оригинал не изменён.",
                    "Could not fully load the text. The original file has not changed.",
                ),
            );
            return None;
        }
        if visual {
            self.notice(
                self.tr(
                    "Открыт исходный текст Markdown.",
                    "Showing the original Markdown syntax.",
                )
                .to_string(),
            );
        }
        Some(h)
    }
    pub fn toggle_formatted(&mut self) {
        let i = self.active();
        let old = self.edit();
        if old.is_null() || !self.snapshot(i) {
            return;
        }
        let was = self.docs.tabs[i].markdown;
        let md = self.pages[i].md;
        let rich = rich::is_formatted(old);
        self.docs.tabs[i].markdown = if rich { 1 } else { 2 };
        self.pages[i].md = true;
        let before = self.prefs.formatting;
        if !rich {
            self.prefs.formatting = true
        }
        self.pages[i].h = NIL;
        if !self.load_editor(i) || (!rich && !rich::is_formatted(self.pages[i].h)) {
            // The fallback plain control isn't a successful switch. Keep the original
            // HWND, selection and undo history when the renderer can't represent data.
            let failed = self.pages[i].h;
            if !failed.is_null() && failed != old {
                unsafe {
                    DestroyWindow(failed);
                }
            }
            self.pages[i].h = old;
            self.pages[i].md = md;
            self.docs.tabs[i].markdown = was;
            self.prefs.formatting = before;
            self.notice(
                self.tr(
                    "Не удалось открыть форматированный вид. Сохранён исходный текст.",
                    "Could not show formatting. The original text was kept.",
                )
                .to_string(),
            );
            return;
        }
        unsafe {
            DestroyWindow(old);
        }
        self.expire_status();
        self.reflow();
        self.status();
        if !self.settings {
            focus(self.edit())
        }
        self.schedule()
    }
    pub fn toggle_formatting_feature(&mut self) {
        if !self.capture_all() {
            return;
        }
        let i = self.active();
        let old = self.edit();
        self.prefs.formatting = !self.prefs.formatting;
        if self.docs.tabs[i].markdown == 2 {
            self.pages[i].h = NIL;
            if !self.load_editor(i) {
                self.pages[i].h = old;
                self.prefs.formatting = !self.prefs.formatting;
                return;
            }
            unsafe {
                DestroyWindow(old);
            }
        }
        for (j, page) in self.pages.iter_mut().enumerate() {
            if j != i && self.docs.tabs[j].markdown == 2 && !page.h.is_null() {
                unsafe {
                    DestroyWindow(page.h);
                }
                page.h = NIL
            }
        }
        self.expire_status();
        self.reflow();
        self.status();
        if !self.settings {
            focus(self.edit())
        }
        self.schedule()
    }
    pub fn reflect_style(&mut self, h: H) {
        let new = if rich::is_formatted(h) { rich::active(h) } else { 0 };
        if new != self.format_active {
            self.format_active = new;
            redraw(self.h)
        }
    }
}
