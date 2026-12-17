pub(crate) fn setting_dropdown(hit: Hit) -> bool {
    matches!(
        hit,
        Hit::ThemeSetting | Hit::OpenSetting | Hit::SessionSetting
    )
}

pub(crate) fn setting_value(hit: Hit, value: u8, ru: bool) -> &'static str {
    let (r, e) = match (hit, value) {
        (Hit::ThemeSetting, 1) => ("Светлая", "Light"),
        (Hit::ThemeSetting, 2) => ("Тёмная", "Dark"),
        (Hit::ThemeSetting, _) => ("Использовать параметры системы", "Use system setting"),
        (Hit::OpenSetting, 1) => ("На новой вкладке", "In a new tab"),
        (Hit::OpenSetting, _) => ("В новом окне", "In a new window"),
        (Hit::SessionSetting, 1) => ("Продолжить предыдущий сеанс", "Continue previous session"),
        (Hit::SessionSetting, _) => ("Начать новый сеанс", "Start a new session"),
        _ => ("", ""),
    };
    if ru {
        r
    } else {
        e
    }
}

#[derive(Copy, Clone)]
enum SettingBlock {
    Title,
    Group(u8),
    Row(Hit),
    About,
}
fn settings_blocks(l: &Layout, v: &View, mut visit: impl FnMut(SettingBlock, Rect)) -> i32 {
    let d = |n| l.d(n);
    let wide = l.width >= d(958);
    let compact = l.width < d(646);
    let narrow = l.width < d(500);
    let margin = if compact { d(16) } else { d(52) };
    let left = margin + v.settings_shift;
    let limit = l.width - margin + v.settings_shift;
    let right = if wide { limit - d(280) } else { limit };
    let mut y = l.title.bottom + if compact { d(16) } else { d(28) };
    let ht = if compact { d(36) } else { d(52) };
    visit(SettingBlock::Title, rect(left, y, limit, y + ht));
    y += ht + if compact { d(16) } else { d(24) };
    let first_body = y;
    for (group, rows) in [
        (0, &[Hit::ThemeSetting][..]),
        (
            1,
            &[Hit::FontSetting, Hit::WrapSetting, Hit::FormatSetting][..],
        ),
        (
            2,
            &[Hit::OpenSetting, Hit::SessionSetting, Hit::RecentSetting][..],
        ),
        (3, &[Hit::SpellSetting][..]),
    ] {
        if group != 0 {
            y += d(16);
        }
        visit(SettingBlock::Group(group), rect(left, y, right, y + d(20)));
        y += d(28);
        for &kind in rows {
            let tall = setting_dropdown(kind) || kind == Hit::WrapSetting;
            let stacks = narrow && (setting_dropdown(kind) || kind == Hit::FontSetting);
            let height = d(if stacks {
                80
            } else if tall && !narrow {
                72
            } else {
                56
            });
            visit(SettingBlock::Row(kind), rect(left, y, right, y + height));
            y += height + d(4);
        }
    }
    let about_top = if wide { first_body } else { y + d(20) };
    let about_left = if wide { right + d(56) } else { left };
    visit(
        SettingBlock::About,
        rect(about_left, about_top, limit, about_top + d(100)),
    );
    y.max(about_top + d(100)) + d(24)
}
/// Reveal an entire card, even if it falls outside the current clipped hit regions.
pub fn reveal_setting(l: &Layout, v: &View, which: Hit) -> i32 {
    let mut scroll = v.settings_scroll;
    settings_blocks(l, v, |kind, r| {
        let key = match kind {
            SettingBlock::Row(hit) => hit,
            SettingBlock::About => Hit::About,
            _ => return,
        };
        if key == which {
            let margin = l.d(6);
            let first = r.top - l.title.bottom - margin;
            let last = r.bottom - l.height + margin;
            scroll = scroll.max(last).min(first);
        }
    });
    scroll.clamp(0, l.settings_max_scroll)
}
fn locate_settings(l: &mut Layout, v: &View) {
    let mut rows = Vec::with_capacity(9);
    let bottom = settings_blocks(l, v, |kind, r| match kind {
        SettingBlock::Row(hit) => rows.push((hit, r)),
        SettingBlock::About => rows.push((Hit::About, r)),
        _ => {}
    });
    let viewport = rect(0, l.title.bottom, l.width, l.height);
    l.settings_max_scroll = (bottom - l.height).max(0);
    let scroll = v.settings_scroll.clamp(0, l.settings_max_scroll);
    for (kind, r) in rows {
        l.put(kind, r.offset(0, -scroll).intersect(viewport));
    }
    if l.settings_max_scroll > 0 {
        let rail = viewport.inset(0, l.d(4));
        let total = l.settings_max_scroll + viewport.height();
        let thumb = ((rail.height() as i64 * viewport.height() as i64 / total.max(1) as i64)
            as i32)
            .max(l.d(28))
            .min(rail.height());
        let top = rail.top
            + ((rail.height() - thumb) as i64 * scroll as i64 / l.settings_max_scroll as i64)
                as i32;
        l.put(
            Hit::SettingsScroll,
            rect(l.width - l.d(12), top, l.width, top + thumb),
        );
    }
}
fn paint_settings(a: &mut Art, l: &Layout, v: &View, c: Colors) {
    let c = c.settings_material();
    let d = |i| l.d(i);
    let compact = l.width < d(646);
    let narrow = l.width < d(500);
    let scroll = v.settings_scroll.clamp(0, l.settings_max_scroll);
    a.fill(a.clip, c.paper);
    settings_blocks(l, v, |kind, r| {
        let r = r.offset(0, -scroll);
        if r.intersect(a.clip).height() == 0 {
            return;
        }
        match kind {
            SettingBlock::Title => a.draw(
                r,
                tx(v, "Настройки", "Settings"),
                Face::Display,
                if compact { 28 } else { 40 },
                c.fg,
                0,
            ),
            SettingBlock::Group(group) => {
                let text = match group {
                    0 => tx(v, "Внешний вид", "Appearance"),
                    1 => tx(v, "Форматирование текста", "Text formatting"),
                    2 => tx(v, "Открытие Блокнота", "Opening Notepad"),
                    _ => tx(v, "Правописание", "Spelling"),
                };
                a.text(r, text, 14, c.fg);
            }
            SettingBlock::Row(hit) => {
                let (symbol, title, desc, summary, toggle) = match hit {
                    Hit::ThemeSetting => (
                        '\u{e790}',
                        tx(v, "Тема приложения", "App theme"),
                        tx(
                            v,
                            "Выберите тему приложения для отображения",
                            "Choose which app theme to display",
                        ),
                        setting_value(hit, v.theme, v.ru),
                        None,
                    ),
                    Hit::FontSetting => ('\u{e8d2}', tx(v, "Шрифт", "Font"), "", v.font, None),
                    Hit::WrapSetting => (
                        '\u{e8e4}',
                        tx(v, "Перенос по словам", "Word wrap"),
                        tx(
                            v,
                            "Вписать текст в окно по умолчанию",
                            "Fit text to the window by default",
                        ),
                        "",
                        Some(v.wrap),
                    ),
                    Hit::FormatSetting => (
                        '\u{e70f}',
                        tx(v, "Форматирование", "Formatting"),
                        "",
                        "",
                        Some(v.formatting),
                    ),
                    Hit::SpellSetting => (
                        '\u{f87b}',
                        tx(v, "Проверка правописания", "Spell check"),
                        "",
                        "",
                        Some(v.spelling),
                    ),
                    Hit::OpenSetting => (
                        '\u{e8e5}',
                        tx(v, "Открытие файлов", "Opening files"),
                        tx(
                            v,
                            "Выберите место открытия файлов",
                            "Choose where your files open",
                        ),
                        setting_value(hit, v.open_tab as u8, v.ru),
                        None,
                    ),
                    Hit::SessionSetting => (
                        '\u{e81c}',
                        tx(v, "При запуске Блокнота", "When Notepad starts"),
                        tx(
                            v,
                            "Выберите, что открывать при запуске",
                            "Choose what to open on startup",
                        ),
                        setting_value(hit, v.session as u8, v.ru),
                        None,
                    ),
                    Hit::RecentSetting => (
                        '\u{e917}',
                        tx(v, "Последние файлы", "Recent files"),
                        "",
                        "",
                        Some(v.recent),
                    ),
                    _ => return,
                };
                let card = if v.pushed == hit {
                    c.pressed
                } else if v.hot == hit {
                    c.hover
                } else {
                    c.card
                };
                let border = if v.keyboard == hit {
                    c.accent
                } else {
                    c.outline
                };
                a.round(r, d(5), border, c.paper);
                a.round(r.inset(1, 1), d(4), card, border);
                let icon_left = r.left + d(10);
                let text_start = r.left + if narrow { d(16) } else { d(48) };
                let right = r.right - d(16);
                let mid = r.cy();
                if !narrow {
                    a.glyph(
                        rect(icon_left, r.top, icon_left + d(28), r.bottom),
                        symbol,
                        16,
                        c.fg,
                    );
                }
                let val_width = if toggle.is_some() {
                    d(if narrow { 54 } else { 115 })
                } else if v.ru {
                    d(244).min(r.width() / 2)
                } else {
                    d(210).min(r.width() / 2)
                };
                let end = if narrow && toggle.is_none() {
                    right - d(24)
                } else {
                    right - val_width
                };
                let is_tall = (!narrow && !desc.is_empty()) || (narrow && toggle.is_none());
                let content = if is_tall {
                    rect(text_start, mid - d(21), end, mid + d(1))
                } else {
                    rect(text_start, r.top, end, r.bottom)
                };
                a.text(content, title, 14, c.fg);
                if !desc.is_empty() && !narrow {
                    a.text(
                        rect(text_start, mid + d(1), end, mid + d(21)),
                        desc,
                        12,
                        c.sub,
                    );
                }
                if let Some(on) = toggle {
                    let sw = rect(right - d(40), mid - d(10), right, mid + d(10));
                    let track = if on { c.accent } else { c.sub };
                    let well = if on { track } else { card };
                    a.round(sw, d(10), track, card);
                    if !on {
                        a.round(sw.inset(1, 1), d(10) - 1, well, track);
                    }
                    let thumb_left = if on { sw.right - d(16) } else { sw.left + d(4) };
                    a.round(
                        rect(thumb_left, mid - d(6), thumb_left + d(12), mid + d(6)),
                        d(6),
                        if on { c.on_accent } else { c.sub },
                        well,
                    );
                    if !narrow {
                        a.draw(
                            rect(end, r.top, sw.left - d(10), r.bottom),
                            if on {
                                tx(v, "Вкл.", "On")
                            } else {
                                tx(v, "Выкл.", "Off")
                            },
                            Face::Text,
                            14,
                            c.fg,
                            2,
                        );
                    }
                } else {
                    let area = if narrow {
                        rect(text_start, mid, right - d(24), mid + d(24))
                    } else {
                        rect(end + d(4), r.top, right - d(26), r.bottom)
                    };
                    a.draw(
                        area,
                        summary,
                        Face::Text,
                        14,
                        c.sub,
                        if narrow { 0 } else { 2 },
                    );
                    a.glyph(
                        rect(right - d(14), r.top, right, r.bottom),
                        '\u{e70d}',
                        12,
                        c.fg,
                    );
                }
            }
            SettingBlock::About => {
                a.draw(
                    rect(r.left, r.top, r.right, r.top + d(20)),
                    tx(v, "Информация о приложении", "About this app"),
                    Face::Bold,
                    14,
                    c.fg,
                    0,
                );
                let panel = rect(r.left, r.top + d(28), r.right, r.bottom);
                hot_bg(a, panel, c, v, Hit::About, c.paper);
                let x = r.left + d(32);
                app_icon(
                    a,
                    rect(r.left, panel.top, r.left + d(28), panel.bottom),
                    c.paper,
                );
                a.text(
                    rect(x, panel.top + d(8), r.right - d(24), panel.cy()),
                    "folio",
                    14,
                    c.fg,
                );
                a.text(
                    rect(x, panel.cy(), r.right - d(24), panel.bottom - d(8)),
                    tx(v, "Справка", "Help"),
                    14,
                    c.accent,
                );
                a.glyph(
                    rect(r.right - d(24), panel.top, r.right - d(6), panel.bottom),
                    '\u{e76c}',
                    12,
                    c.sub,
                );
            }
        }
    });
    let thumb = l.rect(Hit::SettingsScroll);
    if thumb.height() > 0 {
        let width = if active(v, Hit::SettingsScroll) {
            d(6)
        } else {
            d(2).max(2)
        };
        let x = thumb.cx() - width / 2;
        a.round(
            rect(x, thumb.top, x + width, thumb.bottom),
            width / 2,
            c.muted,
            c.paper,
        );
    }
    a.fill(rect(0, l.title.bottom, l.width, l.title.bottom + 1), c.rule);
}
