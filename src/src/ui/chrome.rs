fn active(v: &View, what: Hit) -> bool {
    v.hot == what || v.pushed == what
}
fn hot_bg(a: &Art, r: Rect, c: Colors, v: &View, hit: Hit, bg: u32) {
    if active(v, hit) {
        a.round(
            r,
            a.d(4),
            if v.pushed == hit { c.pressed } else { c.hover },
            bg,
        );
    }
}

fn app_icon(a: &Art, r: Rect, base: u32) {
    // Original miniature bound pad, designed on a 16-DIP grid. No packaged image.
    let d = |i| a.d(i);
    let x = r.cx() - d(8);
    let y = r.cy() - d(8);
    let bx = |l, t, r, b| rect(x + d(l), y + d(t), x + d(r), y + d(b));
    let ink = 0x186899;
    a.round(bx(1, 1, 15, 16), d(2), 0x0872a4, base);
    a.round(bx(1, 1, 15, 6), d(2), 0x42c0ef, 0x0872a4);
    a.fill(bx(2, 5, 14, 14), 0xe1f6ff);
    a.fill(bx(2, 14, 14, 15), 0x80c8e6);
    for j in [3, 6, 9, 12] {
        a.fill(bx(j, 0, j + 1, 3), ink);
    }
    for j in [7, 9, 11] {
        a.fill(bx(4, j, if j == 11 { 10 } else { 12 }, j + 1), 0x89c5db);
    }
}

fn tab_shape(a: &Art, r: Rect, c: Colors) {
    let radius = a.d(8);
    a.round(
        rect(r.left, r.top, r.right, r.bottom + radius),
        radius,
        c.layer,
        c.base,
    );
    let s = a.d(4);
    for i in 0..s {
        let y = (i as f32 + 0.5).min(s as f32);
        let f = (s as f32) - ((s * s) as f32 - y * y).max(0.).sqrt();
        let q = f.floor() as i32;
        let line = r.bottom - s + i;
        let soft = blend(c.base, c.layer, f.fract());
        a.fill(rect(r.left - q, line, r.right + q, line + 1), c.layer);
        a.fill(rect(r.left - q - 1, line, r.left - q, line + 1), soft);
        a.fill(rect(r.right + q, line, r.right + q + 1, line + 1), soft);
    }
}

fn title(a: &mut Art, l: &Layout, v: &View, c: Colors) {
    let d = |n| l.d(n);
    a.fill(l.title, c.base);
    let fg = if v.focused { c.fg } else { c.sub };
    app_icon(a, l.rect(Hit::Icon), c.base);
    if v.settings {
        let r = l.rect(Hit::Back);
        hot_bg(a, r, c, v, Hit::Back, c.base);
        a.glyph(r, '\u{e830}', 16, fg);
        a.text(
            rect(
                l.rect(Hit::Icon).right,
                l.title.top,
                l.rect(Hit::Minimize).left - d(4),
                l.title.bottom,
            ),
            tx(v, "Настройки", "Settings"),
            13,
            fg,
        );
    } else {
        let current = v.active.min(v.tabs.len().saturating_sub(1));
        for i in l.first_tab..l.first_tab + l.visible_tabs {
            if i == current {
                continue;
            }
            let r = l.rect(Hit::Tab(i));
            let hovering = active(v, Hit::Tab(i)) || active(v, Hit::TabClose(i));
            if hovering {
                let hover = if v.pushed == Hit::Tab(i) {
                    c.pressed
                } else {
                    blend(c.base, c.hover, 0.60)
                };
                a.round(r.inset(d(2), d(2)), d(5), hover, c.base);
            } else if i + 1 != current
                && i + 1 < l.first_tab + l.visible_tabs
                && !active(v, Hit::Tab(i + 1))
            {
                a.fill(
                    rect(r.right - 1, r.top + d(8), r.right, r.bottom - d(8)),
                    c.divider,
                );
            }
        }
        if l.visible_tabs > 0 {
            let r = l.rect(Hit::Tab(current));
            let r = if v.tab_offset == 0 {
                r
            } else {
                let shift = v.tab_offset.clamp(
                    l.rect(Hit::Tab(l.first_tab)).left - r.left,
                    l.rect(Hit::Tab(l.first_tab + l.visible_tabs - 1)).right - r.right,
                );
                r.offset(shift, 0)
            };
            tab_shape(a, r, c);
        }
        for i in l.first_tab..l.first_tab + l.visible_tabs {
            let tab = &v.tabs[i];
            let r = l.rect(Hit::Tab(i));
            let chosen = i == current;
            let close = l.rect(Hit::TabClose(i));
            let has_close = close.width() > 0;
            let tr = rect(
                r.left + d(if chosen { 9 } else { 8 }),
                r.top,
                if has_close {
                    close.left - d(4)
                } else {
                    r.right - d(8)
                },
                r.bottom,
            );
            if chosen {
                a.strong(tr, tab.title, 12, fg)
            } else {
                a.text(tr, tab.title, 12, c.sub)
            }
            if has_close {
                let hot = active(v, Hit::TabClose(i));
                if tab.dirty && !hot {
                    let dot = rect(
                        close.cx() - d(3),
                        close.cy() - d(3),
                        close.cx() + d(3),
                        close.cy() + d(3),
                    );
                    a.round(dot, d(3), c.sub, if chosen { c.layer } else { c.base });
                } else {
                    hot_bg(
                        a,
                        close,
                        c,
                        v,
                        Hit::TabClose(i),
                        if chosen { c.layer } else { c.base },
                    );
                    a.glyph(close, '\u{e711}', 12, fg);
                }
            }
        }
        for (item, ch, size) in [
            (Hit::PrevTabs, '\u{e76b}', 8),
            (Hit::NextTabs, '\u{e76c}', 8),
            (Hit::AddTab, '\u{e710}', 12),
        ] {
            let r = l.rect(item);
            if r.width() == 0 {
                continue;
            }
            hot_bg(a, r.inset(1, 1), c, v, item, c.base);
            let disabled = (item == Hit::PrevTabs && current == 0)
                || (item == Hit::NextTabs && current + 1 >= v.tabs.len());
            a.glyph(r, ch, size, if disabled { c.muted } else { fg });
        }
    }
    if v.native_caption {
        return;
    }
    for hit in [Hit::Minimize, Hit::Maximize, Hit::Close] {
        caption(a, l.rect(hit), hit, v, c, fg);
    }
}

// Pixel-aligned caption symbols. Text glyph hinting dropped strokes at 125%
// and changed the visual baseline across fonts. Keep the Win32 hit boxes.
fn caption(a: &Art, r: Rect, hit: Hit, v: &View, c: Colors, fg: u32) {
    if r.width() < 1 || r.height() < 1 {
        return;
    }
    let hovered = v.hot == hit;
    let down = hovered && v.pushed == hit;
    let close = hit == Hit::Close;
    let ink = if close && hovered { 0xffffff } else { fg };
    let bg = match (hovered, close, down) {
        (false, _, _) => c.base,
        (_, true, true) => 0xb1252d,
        (_, true, false) => 0xc42b1c,
        (_, false, true) => c.pressed,
        (_, false, false) => c.hover,
    };
    // Paint the entire button well on every transition, including hover exit.
    a.fill(r, bg);
    let edge = a.d(10).min(r.height()).min(r.width());
    let x = r.left + (r.width() - edge) / 2;
    let y = r.top + (r.height() - edge) / 2;
    let stroke = a.d(1).max(1);
    match hit {
        Hit::Minimize => {
            let line = r.top + (r.height() - stroke) / 2;
            a.fill(rect(x, line, x + edge, line + stroke), ink);
        }
        Hit::Maximize => {
            let outline = |box_rect: Rect| {
                let radius = (stroke + 1).min(box_rect.width() / 2);
                a.round(box_rect, radius, ink, bg);
                a.round(box_rect.inset(stroke, stroke), radius - stroke, bg, ink);
            };
            let box_rect = rect(x, y, x + edge, y + edge);
            if v.maximized {
                let inset = a.d(2).max(stroke + 1);
                // Draw the rear frame first. The hollow front frame must mask
                // its bottom and left edges, even over a transparent title bar.
                outline(rect(x + inset, y, box_rect.right, box_rect.bottom - inset));
                outline(rect(x, y + inset, box_rect.right - inset, box_rect.bottom));
            } else {
                outline(box_rect);
            }
        }
        Hit::Close => {
            // One-pixel diagonals are jagged when drawn as aliased GDI lines.
            // Exact square-pixel coverage for the two 45-degree stems. Blend
            // their union once, so neither diagonal cuts through the other.
            let half = (stroke as f32) * std::f32::consts::FRAC_1_SQRT_2;
            let cdf = |p: f32| {
                let t = (1. - p.abs()).max(0.);
                if p < 0. {
                    0.5 * t * t
                } else {
                    1. - 0.5 * t * t
                }
            };
            for row in 0..edge {
                for col in 0..edge {
                    let delta = (row - col).abs().min((row + col + 1 - edge).abs()) as f32;
                    if delta >= half + 1. {
                        continue;
                    }
                    let coverage = cdf(half - delta) - cdf(-half - delta);
                    a.fill(
                        rect(x + col, y + row, x + col + 1, y + row + 1),
                        blend(bg, ink, coverage),
                    );
                }
            }
        }
        _ => {}
    }
}

fn menu(a: &mut Art, l: &Layout, v: &View, c: Colors) {
    let d = |n| l.d(n);
    a.fill(l.menu, c.layer);
    a.fill(rect(0, l.menu.bottom, l.width, l.menu.bottom + 1), c.rule);
    // The native EDIT starts 6 DIP below the baseline. Fill this gutter
    // ourselves so it cannot retain old settings, search or glass pixels.
    a.fill(
        rect(
            0,
            l.editor.top,
            l.width,
            l.editor.bottom.min(l.editor.top + d(6)),
        ),
        c.paper,
    );
    for (hit, label) in [
        (Hit::File, tx(v, "Файл", "File")),
        (Hit::Edit, tx(v, "Изменить", "Edit")),
        (Hit::View, tx(v, "Просмотр", "View")),
    ] {
        let r = l.rect(hit);
        hot_bg(a, r.inset(1, d(2)), c, v, hit, c.layer);
        a.center(r, label, 14, c.fg);
    }
    for &(hit, _) in &BUTTONS {
        let r = l.rect(hit);
        if r.width() == 0 {
            continue;
        }
        let active_format = v.markdown
            && v.format_active
                & match hit {
                    Hit::Bold => 1,
                    Hit::Italic => 2,
                    Hit::Strike => 4,
                    _ => 0,
                }
                != 0;
        if active_format {
            a.round(
                r.inset(1, d(2)),
                d(4),
                blend(c.layer, c.accent, 0.20),
                c.layer,
            );
        }
        hot_bg(a, r.inset(1, d(2)), c, v, hit, c.layer);
        let fg = if active_format { c.accent } else { c.fg };
        let drop = matches!(hit, Hit::Heading | Hit::List | Hit::Table);
        let cell = if drop {
            a.glyph(
                rect(r.cx() + d(5), r.top, r.cx() + d(18), r.bottom),
                '\u{e70d}',
                9,
                fg,
            );
            rect(r.cx() - d(20), r.top, r.cx() + d(4), r.bottom)
        } else {
            r
        };
        match hit {
            Hit::Heading => a.center(cell, "H1", 16, fg),
            Hit::List => a.glyph(cell, '\u{e8fd}', 16, fg),
            Hit::Bold => a.glyph(cell, '\u{e8dd}', 15, fg),
            Hit::Italic => a.glyph(cell, '\u{e8db}', 15, fg),
            Hit::Strike => {
                a.center(cell, "S", 16, fg);
                a.fill(
                    rect(cell.cx() - d(6), cell.cy(), cell.cx() + d(6), cell.cy() + 1),
                    fg,
                );
            }
            Hit::Link => a.glyph(cell, '\u{e71b}', 16, fg),
            Hit::Table => {
                let k = cell.cx() - d(7);
                let y = cell.cy() - d(6);
                let frame = rect(k, y, k + d(14), y + d(12));
                let bg = if active(v, hit) {
                    if v.pushed == hit {
                        c.pressed
                    } else {
                        c.hover
                    }
                } else {
                    c.layer
                };
                a.round(frame, d(2), fg, bg);
                a.round(frame.inset(1, 1), d(1), bg, fg);
                for x in [k + d(5), k + d(9)] {
                    a.fill(rect(x, y, x + 1, y + d(12)), fg);
                }
                for y1 in [y + d(4), y + d(8)] {
                    a.fill(rect(k, y1, k + d(14), y1 + 1), fg);
                }
            }
            Hit::ClearFormat => {
                a.center(cell.offset(-d(3), -d(2)), "Ab", 14, fg);
                a.glyph(
                    rect(
                        cell.cx() + d(2),
                        cell.cy(),
                        cell.cx() + d(14),
                        cell.cy() + d(12),
                    ),
                    '\u{e75c}',
                    10,
                    fg,
                );
            }
            _ => {}
        }
    }
    for hit in [Hit::More, Hit::Settings] {
        let r = l.rect(hit);
        if r.width() == 0 {
            continue;
        }
        hot_bg(a, r.inset(1, d(2)), c, v, hit, c.layer);
        if hit == Hit::More {
            a.glyph(r, '\u{e712}', 15, c.fg)
        } else {
            a.gear(r, v.gear_turn, c.fg)
        }
    }
}

fn status(a: &mut Art, l: &Layout, v: &View, c: Colors) {
    let d = |n| l.d(n);
    a.fill(l.status, c.layer);
    a.fill(
        rect(0, l.status.top, l.width, l.status.top + 1),
        over(c.layer, if c.dark { 0x19000000 } else { 0x0f000000 }),
    );
    let cells = status_rects(l, v);
    let zoom = format!("{}%", v.zoom.max(1));
    for (i, label) in [
        v.status_pos,
        v.status_chars,
        v.status_format,
        &zoom,
        v.eol,
        v.encoding,
    ]
    .into_iter()
    .enumerate()
    {
        let mut r = cells[i];
        if r.width() == 0 {
            continue;
        }
        if i > 0 {
            a.fill(
                rect(r.left, r.cy() - d(8), r.left + 1, r.cy() + d(8)),
                c.divider,
            );
            r.left += d(8) + 1;
        }
        if i >= 2 {
            let hit = [Hit::StatusFormat, Hit::Zoom, Hit::Eol, Hit::Encoding][i - 2];
            hot_bg(a, r.inset(0, d(2)), c, v, hit, c.layer);
        }
        if i == 2 && v.formatting {
            let name = if label.is_empty() {
                tx(v, "Обычный текст", "Plain text")
            } else {
                label
            };
            a.text(
                rect(r.left, r.top, r.right - d(16), r.bottom),
                name,
                12,
                c.sub,
            );
            let cx = (r.left + name.chars().count() as i32 * d(7) + d(3)).min(r.right - d(14));
            a.glyph(rect(cx, r.top, cx + d(14), r.bottom), '\u{e70d}', 10, c.sub);
        } else {
            a.text(r, label, 12, c.sub);
        }
    }
}

fn find_panel(a: &mut Art, l: &Layout, v: &View, c: Colors) {
    let d = |n| l.d(n);
    let panel = l.panel;
    a.fill(panel, c.paper);
    a.round(panel, d(9), c.outline, c.paper);
    a.round(panel.inset(1, 1), d(8), c.popup, c.outline);
    for (field, focus) in [(l.find, v.find_focus), (l.replace, v.replace_focus)] {
        if field.width() == 0 {
            continue;
        }
        let r = field.inset(-d(9), -d(5));
        a.round(r, d(4), c.outline, c.popup);
        a.round(r.inset(1, 1), d(3), c.field, c.outline);
        let thickness = if focus { d(2) } else { 1 };
        let line = rect(
            r.left + d(2),
            r.bottom - thickness,
            r.right - d(2),
            r.bottom,
        );
        a.fill(line, if focus { c.accent } else { c.muted });
    }
    for (hit, key) in [
        (
            Hit::FindExpand,
            if v.show_replace {
                '\u{e70e}'
            } else {
                '\u{e70d}'
            },
        ),
        (Hit::FindNext, '\u{e74b}'),
        (Hit::FindPrev, '\u{e74a}'),
        (Hit::FindOptions, '\u{e9e9}'),
        (Hit::FindClose, '\u{e711}'),
    ] {
        let r = l.rect(hit);
        if r.width() == 0 {
            continue;
        }
        hot_bg(a, r, c, v, hit, c.popup);
        a.glyph(r, key, if hit == Hit::FindClose { 12 } else { 14 }, c.fg);
    }
    for (hit, name) in [
        (Hit::Replace, tx(v, "Заменить", "Replace")),
        (Hit::ReplaceAll, tx(v, "Заменить все", "Replace all")),
    ] {
        let r = l.rect(hit);
        if r.width() == 0 {
            continue;
        }
        a.round(r, d(4), c.outline, c.popup);
        a.round(
            r.inset(1, 1),
            d(3),
            if active(v, hit) { c.hover } else { c.card },
            c.outline,
        );
        if r.width() < d(70) {
            a.glyph(
                r,
                if hit == Hit::ReplaceAll {
                    '\u{e8ab}'
                } else {
                    '\u{e72c}'
                },
                16,
                c.fg,
            );
        } else {
            a.center(r, name, 14, c.fg);
        }
    }
}

unsafe fn render(hdc: Hdc, l: &Layout, v: &View<'_>) {
    let c = Colors::new(v.dark);
    // Mica Alt is composited by Windows, not sampled or simulated. The
    // editor stays solid. The Settings page adds the active tab tint.
    let band = |region: Rect, paint: fn(&mut Art, &Layout, &View, Colors), title_bar: bool| {
        if v.mica {
            strip_mica(hdc, region, 0, 0, l.dpi, c, |a, material| {
                paint(a, l, v, material)
            });
        } else {
            strip(
                hdc,
                region,
                0,
                0,
                l.dpi,
                (title_bar && v.native_caption).then_some(c.base),
                |a| paint(a, l, v, c),
            );
        }
    };
    band(l.title, title, true);
    if v.settings {
        let mut y = l.title.bottom;
        while y < l.height {
            let bottom = (y + l.d(120)).min(l.height);
            let region = rect(0, y, l.width, bottom);
            band(region, paint_settings, false);
            y = bottom;
        }
    } else {
        let gutter_bottom = l.editor.bottom.min(l.editor.top + l.d(6));
        band(rect(0, l.menu.top, l.width, gutter_bottom), menu, false);
        if l.status.height() > 0 {
            band(l.status, status, false);
        }
    }
}
unsafe fn render_panel(hdc: Hdc, l: &Layout, v: &View<'_>) {
    let p = l.panel;
    if p.width() > 0 {
        strip(hdc, p, -p.left, -p.top, l.dpi, None, |a| {
            find_panel(a, l, v, Colors::new(v.dark))
        });
    }
}
