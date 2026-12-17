#[cfg(test)]
mod design_colors {
    use super::*;
    use std::{ptr::null_mut, time::Instant};

    #[repr(C)]
    #[derive(Default)]
    struct Metrics {
        height: i32,
        ascent: i32,
        descent: i32,
        internal_leading: i32,
        external_leading: i32,
        average_width: i32,
        max_width: i32,
        weight: i32,
        overhang: i32,
        x: i32,
        y: i32,
        first: u16,
        last: u16,
        default_char: u16,
        break_char: u16,
        italic: u8,
        underlined: u8,
        struck: u8,
        pitch: u8,
        charset: u8,
    }
    #[link(name = "gdi32")]
    extern "system" {
        fn GetTextFaceW(dc: Hdc, count: i32, name: *mut u16) -> i32;
        fn GetTextMetricsW(dc: Hdc, metrics: *mut Metrics) -> i32;
        fn GetFontData(dc: Hdc, table: u32, start: u32, out: *mut u8, amount: u32) -> u32;
    }

    struct Dib {
        dc: Hdc,
        old: Raw,
        bmp: Raw,
        pixels: *mut u32,
        width: i32,
        height: i32,
    }
    impl Dib {
        fn new(width: i32, height: i32) -> Self {
            let info = BitmapInfo {
                size: 40,
                width,
                height: -height,
                planes: 1,
                depth: 32,
                compression: 0,
                length: 0,
                ppm_x: 0,
                ppm_y: 0,
                used: 0,
                important: 0,
                colors: 0,
            };
            unsafe {
                let dc = CreateCompatibleDC(null_mut());
                assert!(!dc.is_null());
                let mut pixels = null_mut();
                let bmp = CreateDIBSection(dc, &info, 0, &mut pixels, null_mut(), 0);
                assert!(!bmp.is_null() && !pixels.is_null());
                let old = SelectObject(dc, bmp);
                assert!(!old.is_null() && old as isize != -1);
                Self {
                    dc,
                    old,
                    bmp,
                    pixels,
                    width,
                    height,
                }
            }
        }
        fn pixels(&self) -> &[u32] {
            unsafe {
                GdiFlush();
                std::slice::from_raw_parts(self.pixels, (self.width * self.height) as usize)
            }
        }
    }
    impl Drop for Dib {
        fn drop(&mut self) {
            unsafe {
                SelectObject(self.dc, self.old);
                DeleteObject(self.bmp);
                DeleteDC(self.dc);
            }
        }
    }

    #[test]
    fn actual_gdi_families_and_weights() {
        let target = Dib::new(50, 120);
        for dpi in [96, 120, 144, 192, 288] {
            unsafe {
                strip(target.dc, rect(0, 0, 50, 120), 0, 0, dpi, None, |a| {
                    a.fill(a.clip, 0x202020);
                    for (kind, size, expected, expected_weight) in [
                        (Face::Text, 12, "Segoe UI Variable Small", 400),
                        (Face::Strong, 12, "Segoe UI Variable Small Semibold", 600),
                        (Face::Text, 14, "Segoe UI Variable Text", 400),
                        (Face::Strong, 14, "Segoe UI Variable Text Semibold", 600),
                        (Face::Bold, 14, "Segoe UI Variable Text Bold", 700),
                        (Face::Display, 40, "Segoe UI Variable Display Semibold", 600),
                    ] {
                        let font = a.font(kind, size);
                        assert!(!font.is_null());
                        let old = SelectObject(a.dc, font);
                        let mut family = [0u16; 64];
                        assert!(GetTextFaceW(a.dc, 64, family.as_mut_ptr()) > 0);
                        let len = family.iter().position(|&u| u == 0).unwrap();
                        let family = String::from_utf16(&family[..len]).unwrap();
                        let mut metrics = Metrics::default();
                        assert_ne!(GetTextMetricsW(a.dc, &mut metrics), 0);
                        let variable =
                            GetFontData(a.dc, u32::from_le_bytes(*b"fvar"), 0, null_mut(), 0)
                                != u32::MAX;
                        SelectObject(a.dc, old);
                        assert_eq!(family, expected, "{dpi} dpi, {size} DIP");
                        assert_eq!(metrics.weight, expected_weight, "{dpi} dpi, {family}");
                        assert!(
                            variable,
                            "{family} must not silently map to a static substitute"
                        );
                    }
                });
            }
        }
    }

    #[test]
    fn mica_surfaces_and_antialias_are_premultiplied() {
        let target = Dib::new(220, 84);
        let region = rect(0, 0, target.width, target.height);
        for (dark, alpha, surface, paper) in [
            (true, 0x73, 0x731a1a1a, 0xff272727),
            (false, 0xb3, 0xb3b3b3b3, 0xfff9f9f9),
        ] {
            unsafe {
                strip_mica(target.dc, region, 0, 0, 120, Colors::new(dark), |a, c| {
                    a.fill(a.clip, c.base);
                    a.round(rect(16, 6, 126, 48), 12, c.layer, c.base);
                    a.fill(rect(0, 70, 220, 84), c.paper);
                    a.strong(rect(26, 9, 114, 46), "folio · 1", 12, c.fg);
                });
            }
            let p = target.pixels();
            assert_eq!(p[0], 0);
            assert_eq!(p[26 * 220 + 115], surface);
            assert_eq!(p[82 * 220], paper);
            assert!(p.iter().any(|&x| x >> 24 > 0 && x >> 24 < alpha));
            assert!(p.iter().any(|&x| x >> 24 > alpha && x >> 24 < 255));
            assert!(p
                .iter()
                .all(|&x| [0, 8, 16].into_iter().all(|s| ((x >> s) & 255) <= x >> 24)));
        }
    }

    #[test]
    fn settings_canvas_reuses_the_active_tab_layer_over_mica_and_fallback() {
        let target = Dib::new(1280, 880);
        let tabs = [TabView {
            title: "Test",
            dirty: false,
        }];
        for dark in [true, false] {
            for mica in [true, false] {
                let mut v = View {
                    tabs: &tabs,
                    mica,
                    dark,
                    ru: true,
                    ..View::default()
                };
                let l = make_layout(target.width, target.height, 120, &v);
                let pixels = |y: i32, x: i32| target.pixels()[(y * target.width + x) as usize];
                let tab = l.rect(Hit::Tab(0));
                unsafe { render(target.dc, &l, &v) };
                let chosen = pixels(tab.top + 6, tab.cx());
                let base = pixels(l.title.bottom - 4, 18);
                assert_eq!(
                    base,
                    if mica {
                        0
                    } else if dark {
                        0xff0a0a0a
                    } else {
                        0xffdadada
                    }
                );
                assert_ne!(chosen, base);
                if mica {
                    assert_eq!(chosen, if dark { 0x731a1a1a } else { 0xb3b3b3b3 });
                }

                v.settings = true;
                let l = make_layout(target.width, target.height, 120, &v);
                let ay = l.title.bottom;
                let card = l.rect(Hit::ThemeSetting);
                unsafe { render(target.dc, &l, &v) };
                assert_eq!(pixels(ay - 4, 18), base, "unchanged title material");
                for y in [ay, ay + 4, ay + 81, ay + 406] {
                    assert_eq!(pixels(y, 18), chosen, "Settings layer at y={y}");
                }
                let pc = pixels(card.top + 18, card.right - 14);
                assert_ne!(pc, chosen, "card must remain distinguishable");
                if mica {
                    assert!(pc >> 24 > chosen >> 24, "card over active tint");
                    assert!(target.pixels()[(ay * 1280) as usize..]
                        .iter()
                        .all(|&p| [0, 8, 16].into_iter().all(|c| ((p >> c) & 255) <= p >> 24)));
                }
            }
        }
    }

    #[test]
    #[ignore = "local paint cost sample, not a display framerate"]
    fn settings_mica_paint_cost() {
        for (w, h) in [(1280, 900), (1920, 1000)] {
            let target = Dib::new(w, h);
            for mica in [false, true] {
                let mut times = vec![];
                for iteration in 0..15 {
                    let v = View {
                        settings: true,
                        mica,
                        dark: true,
                        ru: true,
                        settings_shift: -iteration,
                        ..View::default()
                    };
                    let l = make_layout(w, h, 120, &v);
                    let now = Instant::now();
                    unsafe {
                        render(target.dc, &l, &v);
                        GdiFlush();
                    }
                    if iteration >= 3 {
                        times.push(now.elapsed().as_micros());
                    }
                }
                times.sort_unstable();
                println!(
                    "Settings {w}×{h} mica={mica}: median {} µs, max {} µs",
                    times[6], times[11]
                );
            }
        }
    }
    #[test]
    fn title_strip_repaint_cost() {
        // Report a bounded local observation, never assert a machine speed.
        let target = Dib::new(1920, 90);
        let region = rect(0, 0, target.width, target.height);
        let draw = |a: &mut Art, c: Colors| {
            a.fill(a.clip, c.base);
            for i in 0..5 {
                let left = 40 + i * 180;
                let r = rect(left, 8, left + 178, 50);
                if i == 2 {
                    a.round(r, 10, c.layer, c.base);
                    a.strong(r.offset(10, 0), "Безымянный · Untitled", 12, c.fg);
                } else {
                    a.text(r.offset(10, 0), "Новая вкладка · New", 12, c.sub);
                }
                a.glyph(
                    rect(r.right - 30, 10, r.right - 8, 46),
                    '\u{e711}',
                    12,
                    c.fg,
                );
            }
            a.fill(rect(0, 50, 1920, 90), c.layer);
            for (i, name) in ["Файл", "Изменить", "Просмотр"].into_iter().enumerate()
            {
                let x = 15 + i as i32 * 115;
                a.text(rect(x, 50, x + 100, 90), name, 14, c.fg);
            }
            a.gear(rect(1840, 50, 1878, 86), 58, c.fg);
        };
        let colors = Colors::new(true);
        for mica in [false, true] {
            let mut times = Vec::new();
            for i in 0..54 {
                let now = Instant::now();
                unsafe {
                    if mica {
                        strip_mica(target.dc, region, 0, 0, 120, colors, draw);
                    } else {
                        strip(target.dc, region, 0, 0, 120, None, |a| draw(a, colors));
                    }
                    GdiFlush();
                }
                if i >= 4 {
                    times.push(now.elapsed().as_micros());
                }
            }
            times.sort_unstable();
            println!(
                "1920×90 paint mica={mica}: med={}µs p95={}µs (50 frames, offscreen)",
                times[25], times[47]
            );
        }
    }
}
