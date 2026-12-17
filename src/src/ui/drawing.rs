// A narrow top-down DIB per dirty strip avoids a persistent full-window bitmap.
// Native text and controls keep the editor itself out of our paint loop.
const fn win_color(rgb: u32) -> u32 {
    ((rgb >> 16) & 255) | (rgb & 0xff00) | ((rgb & 255) << 16)
}
#[derive(Copy, Clone)]
struct Colors {
    dark: bool,
    base: u32,
    layer: u32,
    paper: u32,
    fg: u32,
    sub: u32,
    muted: u32,
    rule: u32,
    divider: u32,
    hover: u32,
    pressed: u32,
    accent: u32,
    on_accent: u32,
    card: u32,
    popup: u32,
    field: u32,
    outline: u32,
}
impl Colors {
    fn new(dark: bool) -> Self {
        // Installed WinUI 2.7.2 tokens; settings/panel blending is over the
        // actual surface, not over the desktop or a second hard-coded gray.
        let paper = if dark { 0x272727 } else { 0xf9f9f9 }; // Native editor theme.
        let popup = if dark { 0x282828 } else { 0xf9f9f9 }; // TeachingTipBackgroundBrush
        let base = if dark { 0x0a0a0a } else { 0xdadada }; // Mica Alt fallback.
        let (fg, sub, muted, divider, hover, pressed, card, field, accent, on_accent) = if dark {
            (
                0xffffff, 0xc5ffffff, 0x87ffffff, 0x15ffffff, 0x0fffffff, 0x0affffff, 0x0dffffff,
                0x0fffffff, 0x60cdff, 0x000000,
            )
        } else {
            (
                0x1a1a1a, 0x9e000000, 0x72000000, 0x0f000000, 0x09000000, 0x06000000, 0xb3ffffff,
                0xb3ffffff, 0x0067c0, 0xffffff,
            )
        };
        let outline = over(popup, 0x66757575); // SurfaceStrokeColorDefault
        Self {
            dark,
            base,
            layer: paper,
            paper,
            fg,
            sub: over(paper, sub),
            muted: over(paper, muted),
            rule: paper,
            divider: over(paper, divider),
            hover: over(paper, hover),
            pressed: over(paper, pressed),
            accent,
            on_accent,
            card: over(paper, card),
            popup,
            field: over(popup, field),
            outline,
        }
        .on_material(base, false)
    }

    fn settings_material(mut self) -> Self {
        // Reuse the active tab's overlay in both matte passes and in fallback.
        self.paper = self.layer;
        let (card, edge, text, thumb, hover, pressed) = if self.dark {
            (
                0x0dffffff, 0x19000000, 0xc5ffffff, 0x87ffffff, 0x0fffffff, 0x0affffff,
            )
        } else {
            (
                0xb3ffffff, 0x0f000000, 0x9e000000, 0x72000000, 0x09000000, 0x06000000,
            )
        };
        self.card = over(self.paper, card);
        self.outline = over(self.card, edge);
        self.hover = over(self.card, hover);
        self.pressed = over(self.card, pressed);
        self.sub = over(self.card, text);
        self.muted = over(self.paper, thumb);
        self.rule = self.paper;
        self
    }
    fn on_material(mut self, base: u32, active: bool) -> Self {
        // Active tab, main menu and status use the same *translucent* brush.
        self.base = base;
        self.layer = over(base, if self.dark { 0x733a3a3a } else { 0xb3ffffff });
        self.rule = self.layer;
        self.divider = over(base, if self.dark { 0x15ffffff } else { 0x0f000000 });
        self.hover = over(self.layer, if self.dark { 0x0fffffff } else { 0x09000000 });
        self.pressed = over(self.layer, if self.dark { 0x0affffff } else { 0x06000000 });
        if active {
            let (fg, sub) = if self.dark {
                (0xffffffff, 0xc5ffffff)
            } else {
                (0xe4000000, 0x9e000000)
            };
            self.fg = over(self.layer, fg);
            self.sub = over(self.layer, sub);
        }
        self
    }
}

fn over(base: u32, argb: u32) -> u32 {
    let a = argb >> 24;
    let color = |shift: u32| -> u32 {
        let d = (base >> shift) & 255u32;
        let s = (argb >> shift) & 255u32;
        ((d * (255 - a) + s * a + 127u32) / 255) << shift
    };
    color(16) | color(8) | color(0)
}

type Raw = *mut c_void;
#[repr(C)]
struct BitmapInfo {
    size: u32,
    width: i32,
    height: i32,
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
#[repr(C)]
struct Xform {
    xx: f32,
    xy: f32,
    yx: f32,
    yy: f32,
    dx: f32,
    dy: f32,
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(h: Hdc) -> Hdc;
    fn CreateDIBSection(
        h: Hdc,
        b: *const BitmapInfo,
        usage: u32,
        bits: *mut *mut u32,
        section: Raw,
        offset: u32,
    ) -> Raw;
    fn DeleteDC(h: Hdc) -> i32;
    fn DeleteObject(obj: Raw) -> i32;
    fn GetStockObject(kind: i32) -> Raw;
    fn SetDCBrushColor(dc: Hdc, color: u32) -> u32;
    fn SelectObject(h: Hdc, obj: Raw) -> Raw;
    fn SetBkMode(h: Hdc, mode: i32) -> i32;
    fn SetTextColor(h: Hdc, rgb: u32) -> u32;
    fn CreateFontW(
        h: i32,
        w: i32,
        esc: i32,
        orient: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strike: u32,
        charset: u32,
        out_precision: u32,
        clip: u32,
        qual: u32,
        pitch: u32,
        family: *const u16,
    ) -> Raw;
    fn SetViewportOrgEx(h: Hdc, x: i32, y: i32, old: *mut c_void) -> i32;
    fn SaveDC(h: Hdc) -> i32;
    fn RestoreDC(h: Hdc, s: i32) -> i32;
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
    fn RectVisible(h: Hdc, r: *const Rect) -> i32;
    fn GdiFlush() -> i32;
    fn SetGraphicsMode(h: Hdc, m: i32) -> i32;
    fn SetWorldTransform(h: Hdc, m: *const Xform) -> i32;
}
#[link(name = "user32")]
extern "system" {
    fn FillRect(h: Hdc, r: *const Rect, b: Raw) -> i32;
    fn DrawTextW(h: Hdc, txt: *const u16, n: i32, r: *mut Rect, fmt: u32) -> i32;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Face {
    Text,
    Strong,
    Bold,
    Glyph,
    Display,
}
fn font_request(face: Face, dip: i32) -> (&'static str, i32) {
    // GDI maps generic Segoe UI Variable + weight 600 to 700 on this OS.
    // Ask for the named 600 instance, and choose optical size in DIP, not pixels.
    match face {
        Face::Glyph => ("Segoe Fluent Icons", 400),
        Face::Display => ("Segoe UI Variable Display Semibold", 600),
        Face::Bold => ("Segoe UI Variable Text Bold", 700),
        Face::Strong if dip <= 12 => ("Segoe UI Variable Small Semibold", 600),
        Face::Strong => ("Segoe UI Variable Text Semibold", 600),
        Face::Text if dip <= 12 => ("Segoe UI Variable Small", 400),
        Face::Text => ("Segoe UI Variable Text", 400),
    }
}
struct Art {
    dc: Hdc,
    clip: Rect,
    dpi: u32,
    fonts: Vec<(Face, i32, Raw)>,
    brush: Raw,
}
impl Drop for Art {
    fn drop(&mut self) {
        unsafe {
            for &(_, _, font) in &self.fonts {
                DeleteObject(font);
            }
        }
    }
}
impl Art {
    fn d(&self, n: i32) -> i32 {
        scale(n, self.dpi)
    }
    fn fill(&self, r: Rect, rgb: u32) {
        let r = r.intersect(self.clip);
        if r.width() == 0 || r.height() == 0 {
            return;
        }
        unsafe {
            SetDCBrushColor(self.dc, win_color(rgb));
            FillRect(self.dc, &r, self.brush);
        }
    }
    fn round(&self, r: Rect, radius: i32, color: u32, bg: u32) {
        let radius = radius.min(r.width() / 2).min(r.height() / 2).max(0);
        if r.intersect(self.clip).height() == 0 || r.width() == 0 {
            return;
        }
        if radius < 1 {
            self.fill(r, color);
            return;
        }
        self.fill(
            rect(r.left, r.top + radius, r.right, r.bottom - radius),
            color,
        );
        let rr = radius as f32;
        for i in 0..radius {
            let y = rr - i as f32 - 0.5;
            let x = rr - (rr * rr - y * y).max(0.).sqrt();
            let delta = x.floor() as i32;
            let transition = blend(bg, color, 1.0 - x.fract());
            let (left, right) = (r.left + delta, r.right - delta);
            for py in [r.top + i, r.bottom - 1 - i] {
                self.fill(rect(left + 1, py, right - 1, py + 1), color);
                self.fill(rect(left, py, left + 1, py + 1), transition);
                self.fill(rect(right - 1, py, right, py + 1), transition);
            }
        }
    }
    fn font(&mut self, face: Face, dip: i32) -> Raw {
        if let Some(&(_, _, font)) = self.fonts.iter().find(|&&(s, y, _)| s == face && y == dip) {
            return font;
        }
        let (family, weight) = font_request(face, dip);
        let px = self.d(dip);
        let name: Vec<_> = family.encode_utf16().chain(Some(0)).collect();
        let font =
            unsafe { CreateFontW(-px, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 4, 0, name.as_ptr()) };
        if !font.is_null() {
            self.fonts.push((face, dip, font));
        }
        font
    }
    fn draw(&mut self, r: Rect, text: &str, face: Face, size: i32, color: u32, align: u32) {
        let rr = r.intersect(self.clip);
        if rr.width() == 0 || rr.height() == 0 || text.is_empty() {
            return;
        }
        let font = self.font(face, size);
        let mut r = r;
        let mut arr = [0u16; 256];
        let mut count = 0;
        for u in text.encode_utf16().take(arr.len()) {
            arr[count] = u;
            count += 1;
        }
        if count > 0 && (0xD800..=0xDBFF).contains(&arr[count - 1]) {
            count -= 1;
        }
        let flags = align | 0x4 | 0x20 | 0x800 | if face == Face::Glyph { 0 } else { 0x8000 };
        unsafe {
            let old = SelectObject(self.dc, font);
            SetTextColor(self.dc, win_color(color));
            DrawTextW(self.dc, arr.as_ptr(), count as i32, &mut r, flags);
            if !old.is_null() {
                SelectObject(self.dc, old);
            }
        }
    }
    fn text(&mut self, r: Rect, text: &str, size: i32, c: u32) {
        self.draw(r, text, Face::Text, size, c, 0)
    }
    fn strong(&mut self, r: Rect, text: &str, size: i32, c: u32) {
        self.draw(r, text, Face::Strong, size, c, 0)
    }
    fn center(&mut self, r: Rect, text: &str, size: i32, c: u32) {
        self.draw(r, text, Face::Text, size, c, 1)
    }
    fn glyph(&mut self, r: Rect, key: char, size: i32, c: u32) {
        self.draw(r, key.encode_utf8(&mut [0; 4]), Face::Glyph, size, c, 1);
    }
    fn gear(&mut self, r: Rect, turn: u8, color: u32) {
        unsafe {
            if turn == 0 || turn == 255 {
                self.glyph(r, '\u{e713}', 16, color);
                return;
            }
            let saved = SaveDC(self.dc);
            if saved == 0 {
                self.glyph(r, '\u{e713}', 16, color);
                return;
            }
            let (s, c) = (turn as f32 * std::f32::consts::FRAC_PI_4 / 255.).sin_cos();
            let (x, y) = (r.cx() as f32, r.cy() as f32);
            let matrix = Xform {
                xx: c,
                xy: s,
                yx: -s,
                yy: c,
                dx: x - x * c + y * s,
                dy: y - x * s - y * c,
            };
            SetGraphicsMode(self.dc, 2);
            SetWorldTransform(self.dc, &matrix);
            self.glyph(r, '\u{e713}', 16, color);
            RestoreDC(self.dc, saved);
        }
    }
}

fn blend(a: u32, b: u32, t: f32) -> u32 {
    let t = (t.clamp(0., 1.) * 256.0).round() as u32;
    let mix = |n: u32| ((((a >> n) & 255) * (256 - t) + ((b >> n) & 255) * t + 128) >> 8) << n;
    mix(16) | mix(8) | mix(0)
}

unsafe fn strip(
    hdc: Hdc,
    region: Rect,
    dx: i32,
    dy: i32,
    dpi: u32,
    transparent: Option<u32>,
    draw: impl FnOnce(&mut Art),
) {
    let mut draw = Some(draw);
    paint_strip(hdc, region, dx, dy, dpi, transparent, false, |a, _| {
        draw.take().unwrap()(a)
    });
}

unsafe fn strip_mica(
    hdc: Hdc,
    region: Rect,
    dx: i32,
    dy: i32,
    dpi: u32,
    colors: Colors,
    mut draw: impl FnMut(&mut Art, Colors),
) {
    paint_strip(hdc, region, dx, dy, dpi, None, true, |a, backdrop| {
        draw(
            a,
            backdrop.map_or(colors, |base| colors.on_material(base, true)),
        )
    });
}

fn recover_alpha(black: u32, white: u32) -> u32 {
    // Source over black gives premultiplied RGB. Source over white adds
    // (1 - alpha) to every channel. Use the median to reject raster rounding.
    let mut delta = [0, 8, 16].map(|n| ((white >> n) & 255u32).saturating_sub((black >> n) & 255));
    delta.sort_unstable();
    let alpha = 255 - delta[1];
    let channel = |n: u32| ((black >> n) & 255u32).min(alpha) << n;
    (alpha << 24) | channel(16) | channel(8) | channel(0)
}

unsafe fn paint_strip(
    hdc: Hdc,
    region: Rect,
    dx: i32,
    dy: i32,
    dpi: u32,
    transparent: Option<u32>,
    mica: bool,
    mut draw: impl FnMut(&mut Art, Option<u32>),
) {
    use std::ptr::null_mut;
    let (w, h) = (region.width(), region.height());
    if hdc.is_null() || w < 1 || h < 1 || RectVisible(hdc, &region.offset(dx, dy)) == 0 {
        return;
    }
    let info = BitmapInfo {
        size: 40,
        width: w,
        height: -h,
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
    let mut buffer = null_mut();
    let temp = CreateCompatibleDC(hdc);
    let dib = if temp.is_null() {
        null_mut()
    } else {
        CreateDIBSection(hdc, &info, 0, &mut buffer, null_mut(), 0)
    };
    let old = if dib.is_null() {
        null_mut()
    } else {
        SelectObject(temp, dib)
    };
    let buffered = !old.is_null() && old as isize != -1 && !buffer.is_null();
    let dc = if buffered { temp } else { hdc };
    let saved = SaveDC(dc);
    if saved != 0 {
        let (x, y) = if buffered {
            (-region.left, -region.top)
        } else {
            (dx, dy)
        };
        SetViewportOrgEx(dc, x, y, null_mut());
        SetBkMode(dc, 1);
        let mut art = Art {
            dc,
            clip: region,
            dpi,
            brush: GetStockObject(18),
            fonts: Vec::with_capacity(5),
        };
        let count = w as usize * h as usize;
        let mut black = Vec::new();
        if mica && buffered && black.try_reserve_exact(count).is_ok() {
            draw(&mut art, Some(0));
            GdiFlush();
            black.extend_from_slice(std::slice::from_raw_parts(buffer, count));
            draw(&mut art, Some(0xffffff));
        } else {
            draw(&mut art, None);
        }
        RestoreDC(dc, saved);
        drop(art);
        if buffered {
            GdiFlush();
            let pixels = std::slice::from_raw_parts_mut(buffer, count);
            if !black.is_empty() {
                // Most pixels repeat a whole-surface brush; decode each run once.
                let mut last = u64::MAX;
                let mut premultiplied = 0;
                for (px, on_black) in pixels.iter_mut().zip(black) {
                    let key = (u64::from(on_black & 0xffffff) << 24) | u64::from(*px & 0xffffff);
                    if key != last {
                        last = key;
                        premultiplied = recover_alpha(on_black, *px);
                    }
                    *px = premultiplied;
                }
            // The native-caption-only strip still uses a transparent matte
            // when Mica is unavailable.
            } else if let Some(matte) = transparent {
                for px in pixels {
                    *px = if *px & 0x00ff_ffff == matte {
                        0
                    } else {
                        *px | 0xff00_0000
                    };
                }
            } else {
                for px in pixels {
                    *px |= 0xff00_0000;
                }
            }
            BitBlt(
                hdc,
                region.left + dx,
                region.top + dy,
                w,
                h,
                dc,
                0,
                0,
                0x00cc0020,
            );
        }
    }
    if buffered {
        SelectObject(temp, old);
    }
    if !temp.is_null() {
        DeleteDC(temp);
    }
    if !dib.is_null() {
        DeleteObject(dib);
    }
}

#[cfg(test)]
include!("../../tests/design_colors.rs");
