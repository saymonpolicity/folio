//! In-process raster verification only. No screen capture, desktop input,
//! clipboard, user files, or changes to Windows settings.
use super::*;
#[link(name = "gdi32")]
extern "system" {
    fn CreateDIBSection(
        dc: H,
        bi: *const u32,
        usage: u32,
        bits: *mut H,
        section: H,
        offset: u32,
    ) -> H;
    fn GdiFlush() -> i32;
}
struct Raster {
    dc: H,
    bmp: H,
    old: H,
    bits: H,
    n: usize,
}
impl Raster {
    unsafe fn new(w: i32, h: i32) -> Self {
        let dc = CreateCompatibleDC(NIL);
        let b = [
            40u32,
            w as u32,
            (-h) as u32,
            1 | (32 << 16),
            0,
            0,
            0,
            0,
            0,
            0,
        ];
        let mut bits = NIL;
        let bmp = CreateDIBSection(dc, b.as_ptr(), 0, &mut bits, NIL, 0);
        assert!(!bmp.is_null() && !bits.is_null());
        let old = SelectObject(dc, bmp);
        Self {
            dc,
            bmp,
            old,
            bits,
            n: (w * h) as usize,
        }
    }
    fn read(&self) -> Vec<u32> {
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts(self.bits.cast::<u32>(), self.n)
                .iter()
                .map(|p| p & 0xffffff)
                .collect()
        }
    }
    fn native(&self, h: H) -> Vec<u32> {
        send(h, CLIENT, self.dc as _, 4);
        self.read()
    }
}
impl Drop for Raster {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}
#[test]
fn native_edit_pixels_match_every_boundary() {
    unsafe {
        let r = Rc {
            l: 0,
            t: 0,
            r: 394,
            b: 264,
        };
        let parent = create(0, "STATIC", "", WS_POPUP, r, NIL, 0);
        assert!(!parent.is_null());
        let font = CreateFontIndirectW(&log_font("Consolas", 17, false, false));
        let h = create(
            0,
            "EDIT",
            "",
            WS_CHILD | WS_VISIBLE | 0x04010000 | 0x00200000 | 0x1144,
            r,
            parent,
            100,
        );
        assert!(!h.is_null());
        assert_eq!(IsWindowVisible(h), 0);
        crate::events::hook_editor(h, parent);
        send(h, WM_SETFONT, font as _, 0);
        let s = (0..100)
            .map(|i| format!("{i:04} Text 🌙 — строка {i}\r\n"))
            .collect::<String>();
        assert!(set_text(h, &s));
        for ht in [260, 263, 274] {
            SetWindowPos(h, NIL, 0, 0, 394, ht, 0x14);
            send(h, EM_SETMARGINS, 3, 16 | (16 << 16));
            send(h, EM_SETSEL, 0, 6);
            send(h, EM_LINESCROLL, 0, -500);
            let step = edit_height(h, 0, false).unwrap();
            let height = line_rect(h).b.min(client(h).h());
            let width = client(h).w();
            let p = Raster::new(width, height);
            let mut full = p.native(h);
            assert!(full.iter().any(|&rgb| rgb == 0));
            send(h, EM_LINESCROLL, 0, 3);
            let later = p.native(h);
            full.extend_from_slice(&later[((height - 3 * step) * width) as usize..]);
            send(h, EM_LINESCROLL, 0, -3);
            let mut page = Page::new(h, step, height).unwrap();
            let mut actual = 0;
            let mut frames = 0;
            for pos in (0..=3 * step).chain((0..3 * step).rev()).chain([
                1,
                2 * step + 2,
                step - 1,
                3 * step - 4,
                5,
                0,
            ]) {
                actual = page.update(h, actual, pos as i64);
                for py in 0..height {
                    assert_eq!(
                        actual + page.click_delta(py) + py / step,
                        (pos + py) / step,
                        "mouse hit at y={py} pos={pos}"
                    );
                }
                page.blit(p.dc);
                let pixels = p.read();
                let first = (pos * width) as usize;
                let expected = &full[first..first + pixels.len()];
                let mismatches = pixels.iter().zip(expected).filter(|(a, b)| a != b).count();
                assert_eq!(mismatches,0,"native pixels at height={height}, step={step}, pos={pos}, anchor={actual}, offset={}",page.shift);
                frames += 1;
            }
            println!("EDIT: {frames} exact pixel frames, h={height} line={step}");
            assert_eq!(selection(h), (0, 6));
            assert_eq!(text(h), s);
        }
        DestroyWindow(h);
        DestroyWindow(parent);
        DeleteObject(font);
    }
}
#[test]
fn device_filter_and_step() {
    for device in [0, 2] {
        for delta in [-120i16, -60, -30, -15, 15, 30, 60, 120] {
            let w = (delta as u16 as usize) << 16;
            assert!(discrete(device, w));
            for m in [1, 2, 4, 8, 16] {
                assert!(!discrete(device, w | m));
            }
        }
    }
    for device in [1, 4, 8, 16] {
        assert!(!discrete(device, 120 << 16));
    }
    assert!(!discrete(2, 0));
    assert_eq!(step(0, 600, 20), 0);
    assert_eq!(step(3, 600, 20), 60);
    assert_eq!(step(u32::MAX, 600, 20), 580);
}
#[test]
fn independent_of_tick_rate() {
    for hz in [60., 90., 120., 144., 240.] {
        let mut m = Motion::rest(0.);
        for _ in 0..8 {
            m.add(7.5, 1000.)
        }
        assert_eq!(m.goal, 60.);
        let mut paints = 0;
        while m.advance(1. / hz, 60.) {
            assert!(m.position > 0. && m.position < 60.);
            paints += 1;
            assert!(paints < 100);
        }
        assert_eq!(m.position, 60.);
        assert!(paints >= 9);
        assert!((0.16..0.23).contains(&(paints as f64 / hz)));
    }
}
