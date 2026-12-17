#![allow(dead_code)]
#[path = "../src/ui.rs"]
mod ui;
use std::ptr::null_mut;
use ui::*;
#[repr(C)]
struct Info {
    size: u32,
    w: i32,
    h: i32,
    planes: u16,
    depth: u16,
    compression: u32,
    length: u32,
    ppm_x: i32,
    ppm_y: i32,
    used: u32,
    important: u32,
    colors: u32,
}
#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(h: Hdc) -> Hdc;
    fn DeleteDC(h: Hdc) -> i32;
    fn DeleteObject(h: Hdc) -> i32;
    fn SelectObject(h: Hdc, obj: Hdc) -> Hdc;
    fn CreateDIBSection(
        h: Hdc,
        b: *const Info,
        usage: u32,
        bits: *mut *mut u32,
        section: Hdc,
        offset: u32,
    ) -> Hdc;
    fn GdiFlush() -> i32;
    fn SetStretchBltMode(dc: Hdc, mode: i32) -> i32;
    fn SetBrushOrgEx(dc: Hdc, x: i32, y: i32, old: Hdc) -> i32;
    fn StretchBlt(
        dest: Hdc,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        src: Hdc,
        sx: i32,
        sy: i32,
        sw: i32,
        sh: i32,
        op: u32,
    ) -> i32;
    fn BitBlt(
        dest: Hdc,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        src: Hdc,
        sx: i32,
        sy: i32,
        op: u32,
    ) -> i32;
}
#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcess() -> Hdc;
}
#[link(name = "user32")]
extern "system" {
    fn GetGuiResources(p: Hdc, t: u32) -> u32;
}
pub(crate) struct Screen {
    pub(crate) dc: Hdc,
    dib: Hdc,
    prev: Hdc,
    p: *mut u32,
    pub(crate) w: i32,
    pub(crate) h: i32,
}
impl Screen {
    pub(crate) unsafe fn new(w: i32, h: i32) -> Self {
        let dc = CreateCompatibleDC(null_mut());
        assert!(!dc.is_null());
        let info = Info {
            size: 40,
            w,
            h: -h,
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
        let mut p = null_mut();
        let dib = CreateDIBSection(dc, &info, 0, &mut p, null_mut(), 0);
        assert!(!p.is_null() && !dib.is_null());
        let prev = SelectObject(dc, dib);
        Self {
            dc,
            dib,
            prev,
            p,
            w,
            h,
        }
    }
    pub(crate) unsafe fn pixels(&mut self) -> &mut [u32] {
        GdiFlush();
        std::slice::from_raw_parts_mut(self.p, (self.w * self.h) as usize)
    }
    // Contact sheet of independent chrome renders, not captures of a desktop.
    unsafe fn add(&mut self, src: &Self, name: &str) {
        let (x, y, w) = match name {
            "light" => (18, 20, 612),
            "dark" => (648, 24, 614),
            "settings" => (18, 305, 686),
            "narrow" => (722, 305, 327),
            "dense" => (1067, 305, 195),
            "minimum" => (1067, 460, 195),
            _ => return,
        };
        self.place(src, x, y, w);
    }
    pub(crate) unsafe fn place(&mut self, src: &Self, x: i32, y: i32, w: i32) {
        let h = (src.h * w + src.w / 2) / src.w;
        assert!(x + w < self.w && y + h < self.h);
        let width = self.w as usize;
        let pixels = self.pixels();
        for row in (y - 1)..(y + h + 1) {
            let start = row as usize * width + x as usize - 1;
            pixels[start..start + w as usize + 2].fill(0xffc9cdd4);
        }
        SetStretchBltMode(self.dc, 4);
        SetBrushOrgEx(self.dc, 0, 0, null_mut());
        assert_ne!(
            StretchBlt(self.dc, x, y, w, h, src.dc, 0, 0, src.w, src.h, 0x00cc0020),
            0
        );
    }
    pub(crate) unsafe fn save(&mut self, name: &str) {
        let mut d = vec![0u8; 54];
        d[0..2].copy_from_slice(b"BM");
        let bytes = (self.w * self.h * 4) as u32;
        d[2..6].copy_from_slice(&(54 + bytes).to_le_bytes());
        d[10..14].copy_from_slice(&54u32.to_le_bytes());
        d[14..18].copy_from_slice(&40u32.to_le_bytes());
        d[18..22].copy_from_slice(&self.w.to_le_bytes());
        d[22..26].copy_from_slice(&(-self.h).to_le_bytes());
        d[26] = 1;
        d[28] = 32;
        d[34..38].copy_from_slice(&bytes.to_le_bytes());
        GdiFlush();
        d.extend_from_slice(std::slice::from_raw_parts(
            self.p.cast::<u8>(),
            bytes as usize,
        ));
        std::fs::write(format!("tests/design-{}.bmp", name), d).unwrap();
    }
}
impl Drop for Screen {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.prev);
            DeleteObject(self.dib);
            DeleteDC(self.dc);
        }
    }
}

fn dpx(d: i32, dpi: i32) -> i32 {
    (d * dpi + 48) / 96
}
#[test]
fn geometry() {
    let tabs = [TabView {
        title: "Test",
        dirty: false,
    }; 40];
    for dpi in [96, 120, 144, 192, 288] {
        for w in [
            320, 363, 460, 480, 498, 501, 645, 646, 737, 850, 957, 958, 990, 1024, 1200, 1512, 1920,
        ] {
            let (w, h) = (w * dpi / 96, 400 * dpi / 96);
            for n in [1, 2, 4, 12, 40] {
                for ru in [false, true] {
                    let v = View {
                        tabs: &tabs[..n],
                        active: n - 1,
                        ru,
                        show_status: true,
                        formatting: true,
                        markdown: true,
                        show_find: true,
                        show_replace: true,
                        ..View::default()
                    };
                    let l = layout(w, h, dpi as u32, &v);
                    assert_ne!(l.rect(Hit::Tab(n - 1)).width(), 0, "tab {n} at {w}");
                    assert!(l.find.width() > 0 && l.replace.width() > 0 && l.editor.height() > 0);
                    assert_eq!(l.editor.top, l.menu.bottom + 1);
                    assert!(l.panel.right < l.width - dpx(8, dpi));
                    assert_eq!(l.status.top, l.editor.bottom);
                    if l.visible_tabs < n {
                        assert!(
                            l.rect(Hit::PrevTabs).width() > 0 && l.rect(Hit::NextTabs).width() > 0,
                            "{w}, dpi={dpi}, n={n}"
                        );
                    }
                    if w >= dpx(500, dpi) && n == 1 {
                        assert_eq!(l.rect(Hit::AddTab).height(), dpx(35, dpi) - dpx(11, dpi));
                    }
                    for (hit, r) in &l.regions {
                        assert!(
                            r.left >= 0 && r.right <= l.width && r.top >= 0 && r.bottom <= l.height
                        );
                        if matches!(hit, Hit::Tab(_) | Hit::Drag | Hit::FindPanel) {
                            continue;
                        }
                        let center = l.hit((r.left + r.right) / 2, (r.top + r.bottom) / 2);
                        assert_eq!(*hit, center, "at {w} × {h} dpi {dpi} n={n} RU={ru}");
                    }
                    let plain = View {
                        markdown: false,
                        ..v
                    };
                    let plain_layout = layout(w, h, dpi as u32, &plain);
                    // The toolbar stays visible; whether formatting is enabled
                    // is determined by the command, not by geometry.
                    assert_eq!(plain_layout.rect(Hit::Bold), l.rect(Hit::Bold));
                    assert_eq!(
                        plain_layout.rect(Hit::StatusFormat),
                        l.rect(Hit::StatusFormat)
                    );
                    if w >= dpx(1024, dpi) {
                        assert!(plain_layout.rect(Hit::StatusFormat).width() > 0);
                        assert!(l.rect(Hit::Bold).width() > 0);
                    }
                    let v = View {
                        settings: true,
                        settings_scroll: i32::MAX,
                        ..v
                    };
                    let l = layout(w, h, dpi as u32, &v);
                    assert!(l.rect(Hit::RecentSetting).height() > 0);
                    assert!(l.editor.width() == 0 && l.panel.height() == 0);
                    let v = View {
                        settings_scroll: 0,
                        spelling: true,
                        ..v
                    };
                    let l = layout(w, dpx(1150, dpi), dpi as u32, &v);
                    let r = l.rect(Hit::SpellSetting);
                    assert!(r.height() > 0 && r.width() > 0);
                    assert!(r.top > l.rect(Hit::RecentSetting).bottom);
                    assert_eq!(
                        l.hit((r.left + r.right) / 2, (r.top + r.bottom) / 2),
                        Hit::SpellSetting
                    );
                }
            }
        }
    }
}

unsafe fn check_caption_buttons() {
    let mut board = Screen::new(1280, 404);
    board.pixels().fill(0xffe7ecf0);
    let mut y = 9;
    let mut cases = 0;
    for dpi in [96, 120, 144, 192, 288] {
        let width = dpx(640, dpi);
        let height = dpx(40, dpi);
        let mut target = Screen::new(width, height);
        for mica in [false, true] {
            for dark in [false, true] {
                for maximized in [false, true] {
                    let mut v = View {
                        dark,
                        focused: true,
                        mica,
                        maximized,
                        ..View::default()
                    };
                    let l = layout(width, dpx(320, dpi), dpi as u32, &v);
                    paint(target.dc, &l, &v);
                    let raw = target.pixels().to_vec();
                    let symbols = [Hit::Minimize, Hit::Maximize, Hit::Close];
                    let b = l.rect(Hit::Minimize);
                    let button_pixels = |buf: &[u32], r: Rect| -> Vec<u32> {
                        buf.chunks(width as usize)
                            .flat_map(|row| row[r.left as usize..r.right as usize].iter().copied())
                            .collect()
                    };
                    let source_dc = target.dc;
                    let sheet = |column: i32| {
                        let cap_width = width - b.left;
                        assert_ne!(
                            BitBlt(
                                board.dc,
                                column * 422 + 217 - cap_width / 2,
                                y,
                                cap_width,
                                height,
                                source_dc,
                                b.left,
                                0,
                                0x00cc0020
                            ),
                            0
                        );
                    };
                    if !mica && dark == maximized {
                        sheet(if dark { 1 } else { 0 });
                    }
                    for hit in symbols {
                        let r = l.rect(hit);
                        let normal = button_pixels(&raw, r);
                        let bg = normal[0];
                        assert_eq!(bg == 0, mica);
                        let (mut x0, mut y0, mut x1, mut y1) = (r.width(), r.height(), -1, -1);
                        for (idx, &color) in normal.iter().enumerate() {
                            if color == bg {
                                continue;
                            }
                            let x = idx as i32 % r.width();
                            let y = idx as i32 / r.width();
                            x0 = x0.min(x);
                            x1 = x1.max(x);
                            y0 = y0.min(y);
                            y1 = y1.max(y);
                        }
                        assert_eq!(x1 - x0 + 1, dpx(10, dpi), "{hit:?} width at {dpi}");
                        assert_eq!(
                            y1 - y0 + 1,
                            dpx(if hit == Hit::Minimize { 1 } else { 10 }, dpi),
                            "{hit:?} height at {dpi}"
                        );
                        assert!((r.width() - 1 - x0 - x1).abs() <= 1);
                        assert!((r.height() - 1 - y0 - y1).abs() <= 1);
                        if hit == Hit::Maximize {
                            let px = |x: i32, y: i32| normal[(y * r.width() + x) as usize];
                            assert_eq!(px((x0 + x1) / 2, (y0 + y1) / 2), bg);
                            assert_eq!(px(x0, y0 + 1) == bg, maximized);
                        }
                        v.hot = hit;
                        paint(target.dc, &l, &v);
                        let over = button_pixels(target.pixels(), r);
                        assert_ne!(over[0], bg);
                        if hit == Hit::Close {
                            assert_eq!(over[0], 0xffc42b1c);
                            if !mica && dark && !maximized {
                                sheet(2);
                            }
                        }
                        v.pushed = hit;
                        paint(target.dc, &l, &v);
                        assert_ne!(button_pixels(target.pixels(), r)[0], over[0]);
                        v.hot = Hit::None;
                        paint(target.dc, &l, &v);
                        assert_eq!(
                            button_pixels(target.pixels(), r),
                            normal,
                            "Hover residue at {dpi} on {hit:?}"
                        );
                        v.pushed = Hit::None;
                        cases += 1;
                    }
                }
            }
        }
        y += height + 9;
    }
    if std::env::var_os("DESIGN_IMAGES").is_some() {
        board.save("captions");
    }
    println!("Caption cases (size, centering, rest, hover, press, leave): {cases}");
}

#[test]
fn smoke_paint() {
    unsafe {
        check_caption_buttons();
    }
    let tabs = [
        TabView {
            title: "Без имени",
            dirty: false,
        },
        TabView {
            title: "Летние планы.md",
            dirty: true,
        },
        TabView {
            title: "Readme.txt",
            dirty: false,
        },
    ];
    unsafe {
        let mut contact = std::env::var_os("DESIGN_IMAGES").map(|_| {
            let mut board = Screen::new(1280, 850);
            board.pixels().fill(0xffe8ebef);
            board
        });
        for (name, w, h, dpi, dark, settings, search, mica, ru) in [
            ("light", 1024, 440, 96, false, false, false, false, false),
            ("dark", 1220, 510, 120, true, false, true, false, true),
            ("dense", 600, 425, 144, true, false, true, false, true),
            ("minimum", 400, 400, 120, true, false, true, false, true),
            ("settings", 1310, 1000, 120, true, true, false, false, true),
            ("narrow", 475, 760, 120, false, true, false, false, true),
            ("mica", 1250, 490, 120, true, false, false, true, true),
        ] {
            let mut screen = Screen::new(w, h);
            let tabs = if ru { &tabs[..] } else { &tabs[2..] };
            let v = View {
                tabs,
                active: if ru { 1 } else { 0 },
                ru,
                dark,
                mica,
                focused: true,
                settings,
                show_status: true,
                status_pos: if ru {
                    "Строка 1, столбец 1"
                } else {
                    "Ln 1, Col 1"
                },
                status_chars: if ru {
                    "0 символов"
                } else {
                    "0 characters"
                },
                status_format: if ru {
                    "Синтаксис Markdown"
                } else {
                    "Plain text"
                },
                zoom: 100,
                eol: "Windows (CRLF)",
                encoding: "UTF-8",
                format_active: if search { 1 } else { 0 },
                formatting: true,
                markdown: true,
                spelling: dark,
                font: "Consolas, 11 пт",
                theme: if dark { 2 } else { 1 },
                session: true,
                wrap: true,
                open_tab: true,
                recent: false,
                show_find: search,
                show_replace: search,
                find_focus: search,
                ..View::default()
            };
            let l = layout(w, h, dpi, &v);
            let bg = palette(dark).0;
            screen.pixels().fill(bg | 0xff000000);
            if !settings {
                let y = l.editor.top as usize;
                screen.pixels()[y * w as usize] = 0xffea0ffc;
            }
            paint(screen.dc, &l, &v);
            if !settings {
                let y = l.editor.top as usize;
                assert_eq!(
                    screen.pixels()[y * w as usize],
                    bg | 0xff000000,
                    "editor top gutter"
                );
            }
            if search {
                let r = l.panel;
                let sub = Screen::new(r.width(), r.height());
                paint_panel(sub.dc, &l, &v);
                BitBlt(
                    screen.dc,
                    r.left,
                    r.top,
                    r.width(),
                    r.height(),
                    sub.dc,
                    0,
                    0,
                    0x00cc0020,
                );
            }
            let title = &screen.pixels()[..(w * l.title.height()) as usize];
            let clear = title.iter().filter(|&&x| x == 0).count();
            let opaque = title.iter().filter(|&&x| x >> 24 == 255).count();
            println!(
                "{name}: transparent={clear} opaque={opaque} bytes={} gdi={}",
                title.len() * 4,
                GetGuiResources(GetCurrentProcess(), 0)
            );
            assert!(opaque > 0);
            if mica {
                assert!(clear > 0);
            } else {
                assert_eq!(clear, 0);
            }
            if let Some(board) = &mut contact {
                screen.save(name);
                board.add(&screen, name);
            }
        }
        if let Some(mut board) = contact {
            board.save("contact");
        }
        let target = Screen::new(960, 660);
        let v = View {
            tabs: &tabs,
            show_status: true,
            formatting: true,
            markdown: true,
            focused: true,
            gear_turn: 121,
            ..View::default()
        };
        let l = layout(960, 660, 96, &v);
        paint(target.dc, &l, &v);
        let start = GetGuiResources(GetCurrentProcess(), 0);
        for _ in 0..80 {
            paint(target.dc, &l, &v);
        }
        GdiFlush();
        let end = GetGuiResources(GetCurrentProcess(), 0);
        println!("GDI per process (80 repaints): {start} -> {end}");
        assert!(end <= start + 1);
    }
}
