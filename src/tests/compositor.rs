//! Manually run, opt-in renderer integration test. Only the synthetic window
//! created in this process can be captured. No display capture, no screen DC,
//! no cursor movement or global input injection. Keep only the synthetic
//! header and corners. FOLIO_QA_STATIONARY=1 moves our own test HWND under
//! the resting cursor; FOLIO_QA_WIDE=1 adds a series of live resize cases.
//! cargo test compositor -- --ignored --nocapture --test-threads=1
use crate::{
    app::{App, APP},
    events, frame,
    settings::Prefs,
    storage::SessionStore,
    win::*,
};
use std::{
    ffi::c_void,
    mem::{transmute, zeroed},
    path::PathBuf,
    ptr::null,
    time::{Duration, Instant},
};
#[link(name = "user32")]
extern "system" {
    fn SetThreadDpiAwarenessContext(c: H) -> H;
    fn PeekMessageW(m: *mut Msg, h: H, mi: u32, ma: u32, flags: u32) -> i32;
    fn SetActiveWindow(h: H) -> H;
    fn GetActiveWindow() -> H;
    fn GetCursorPos(p: *mut Point) -> i32;
    fn FindWindowExW(h: H, prev: H, class: *const u16, name: *const u16) -> H;
    fn GetWindow(h: H, cmd: u32) -> H;
    fn GetWindowThreadProcessId(h: H, p: *mut u32) -> u32;
}
#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);
const fn guid(v: u128) -> Guid {
    Guid(
        (v >> 96) as _,
        (v >> 80) as _,
        (v >> 64) as _,
        (v as u64).to_be_bytes(),
    )
}
type P = *mut c_void;
#[derive(Default)]
struct Com(P);
impl Com {
    unsafe fn method(&self, i: usize) -> P {
        assert!(!self.0.is_null());
        *(*(self.0 as *const *const P)).add(i)
    }
    unsafe fn query(&self, id: u128) -> Com {
        let mut p = Com::default();
        ok(transmute::<
            P,
            unsafe extern "system" fn(P, *const Guid, *mut P) -> i32,
        >(self.method(0))(self.0, &guid(id), &mut p.0));
        p
    }
    unsafe fn close(&self) {
        let c = self.query(0x30d5a829_7fa4_4026_83bb_d75bae4ea99e);
        ok(transmute::<P, unsafe extern "system" fn(P) -> i32>(
            c.method(6),
        )(c.0))
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                transmute::<P, unsafe extern "system" fn(P) -> u32>(self.method(2))(self.0);
            }
        }
    }
}
#[track_caller]
fn ok(hr: i32) {
    assert!(hr >= 0, "HRESULT {:08x}", hr as u32)
}
macro_rules! call{($a:expr,$i:expr,$($t:ty => $x:expr),* $(,)?)=>{ok(transmute::<P,unsafe extern "system" fn(P,$($t,)*)->i32>($a.method($i))($a.0,$($x,)*))}}
macro_rules! api {
    ($lib:expr,$name:literal,$ty:ty) => {{
        let fun = function($lib, concat!($name, "\0").as_bytes());
        assert!(!fun.is_null(), $name);
        transmute::<P, $ty>(fun)
    }};
}
unsafe fn factory(co: usize, name: &str, id: u128) -> Com {
    let mut s = NIL;
    let w = wide(name);
    ok(api!(
        co,
        "WindowsCreateString",
        unsafe extern "system" fn(*const u16, u32, *mut H) -> i32
    )(w.as_ptr(), w.len() as u32 - 1, &mut s));
    let mut c = Com::default();
    let hr = api!(
        co,
        "RoGetActivationFactory",
        unsafe extern "system" fn(H, *const Guid, *mut P) -> i32
    )(s, &guid(id), &mut c.0);
    api!(
        co,
        "WindowsDeleteString",
        unsafe extern "system" fn(H) -> i32
    )(s);
    ok(hr);
    c
}
#[repr(C)]
#[derive(Default, Debug, Clone, Copy)]
struct Size {
    i: i32,
    j: i32,
}
#[repr(C)]
#[derive(Default)]
struct Mapped {
    p: P,
    step: u32,
    slice: u32,
}
struct Device {
    device: Com,
    context: Com,
    rt: Com,
    interop: Com,
    pools: Com,
}
impl Device {
    unsafe fn new() -> Self {
        let co = dll("combase.dll");
        ok(api!(
            co,
            "RoInitialize",
            unsafe extern "system" fn(i32) -> i32
        )(0));
        let d3d = dll("d3d11.dll");
        let mut device = Com::default();
        let mut context = Com::default();
        let mut rt = Com::default();
        let create = api!(
            d3d,
            "D3D11CreateDevice",
            unsafe extern "system" fn(
                P,
                u32,
                H,
                u32,
                *const u32,
                u32,
                u32,
                *mut P,
                *mut u32,
                *mut P,
            ) -> i32
        );
        let mut level = 0;
        let mut hr = create(
            NIL,
            1,
            NIL,
            32,
            null(),
            0,
            7,
            &mut device.0,
            &mut level,
            &mut context.0,
        );
        if hr < 0 {
            hr = create(
                NIL,
                5,
                NIL,
                32,
                null(),
                0,
                7,
                &mut device.0,
                &mut level,
                &mut context.0,
            );
        }
        ok(hr);
        let dx = device.query(0x54ec77fa_1377_44e6_8c32_88fd5f44c84c);
        ok(api!(
            d3d,
            "CreateDirect3D11DeviceFromDXGIDevice",
            unsafe extern "system" fn(P, *mut P) -> i32
        )(dx.0, &mut rt.0));
        let interop = factory(
            co,
            "Windows.Graphics.Capture.GraphicsCaptureItem",
            0x3628e81b_3cac_4c60_b7f4_23ce0e0c3356,
        );
        let pools = factory(
            co,
            "Windows.Graphics.Capture.Direct3D11CaptureFramePool",
            0x589b103f_6bbc_5df5_a991_02e28b3b66d5,
        );
        Self {
            device,
            context,
            rt,
            interop,
            pools,
        }
    }
    unsafe fn open(&self, h: H) -> Stream {
        self.open_frame(h, NIL, false)
    }
    unsafe fn open_with_secondary(&self, h: H) -> Stream {
        self.open_frame(h, NIL, true)
    }
    unsafe fn open_fixture(&self, h: H, owner: H) -> Stream {
        self.open_frame(h, owner, false)
    }
    unsafe fn open_frame(&self, h: H, owner: H, secondary: bool) -> Stream {
        let mut pid = 0;
        assert!(GetWindowThreadProcessId(h, &mut pid) != 0 && pid == std::process::id());
        let synthetic = APP.with(|a| a.borrow().as_ref().unwrap().h);
        if owner.is_null() {
            assert_eq!(h, synthetic);
        } else {
            assert_eq!(synthetic, owner);
            assert_eq!(GetWindow(h, 4), owner);
            assert_eq!(text(h), "folio");
        }
        let mut item = Com::default();
        call!(self.interop,3,H=>h,*const Guid=>&guid(0x79c3f95b_31f7_4ec2_a464_632ef5d30760),*mut P=>&mut item.0);
        let mut size = Size::default();
        call!(item,7,*mut Size=>&mut size);
        assert!(size.i >= 240 && size.j >= 130);
        let mut pool = Com::default();
        call!(self.pools,6,P=>self.rt.0,u32=>87,i32=>2,Size=>size,*mut P=>&mut pool.0);
        let mut session = Com::default();
        call!(pool,10,P=>item.0,*mut P=>&mut session.0);
        if secondary {
            // Win11 24H2 GraphicsCaptureSession.IncludeSecondaryWindows.
            let side = session.query(0xd7419236_be20_5e9f_bcd6_c4e98fd6afdc);
            call!(side,7,bool=>true);
            let cursor = session.query(0x2c39ae40_7d2e_5044_804e_8b6799d4cf9e);
            call!(cursor,7,bool=>false);
        }
        call!(session, 6,);
        Stream {
            session,
            pool,
            size,
        }
    }
    unsafe fn pixels(&self, f: &Com, size: Size, width: u32, height: u32) -> Vec<u8> {
        self.region(f, size.i as u32 - width, 0, width, height)
    }
    unsafe fn region(&self, f: &Com, x: u32, y: u32, width: u32, height: u32) -> Vec<u8> {
        let mut surface = Com::default();
        call!(f,6,*mut P=>&mut surface.0);
        let access = surface.query(0xa9b3d012_3df2_4ee3_b8d1_8695f457d3c1);
        let mut texture = Com::default();
        call!(access,3,*const Guid=>&guid(0x6f15aaf2_d208_4e89_9ab4_489535d34f9c),*mut P=>&mut texture.0);
        let desc = [width, height, 1, 1, 87, 1, 0, 3, 0, 0x20000, 0];
        let mut dst = Com::default();
        call!(self.device,5,*const u32=>desc.as_ptr(),P=>NIL,*mut P=>&mut dst.0);
        let bounds = [x, y, 0, x + width, y + height, 1];
        let ctx = &self.context;
        transmute::<P, unsafe extern "system" fn(P, P, u32, u32, u32, u32, P, u32, *const u32)>(
            ctx.method(46),
        )(ctx.0, dst.0, 0, 0, 0, 0, texture.0, 0, bounds.as_ptr());
        let mut map = Mapped::default();
        call!(ctx,14,P=>dst.0,u32=>0,u32=>1,u32=>0,*mut Mapped=>&mut map);
        let mut result = Vec::new();
        assert!(map.step >= width * 4);
        for row in 0..height {
            result.extend_from_slice(std::slice::from_raw_parts(
                (map.p as *const u8).add((map.step * row) as usize),
                width as usize * 4,
            ));
        }
        transmute::<P, unsafe extern "system" fn(P, P, u32)>(ctx.method(15))(ctx.0, dst.0, 0);
        result
    }
}
struct Stream {
    session: Com,
    pool: Com,
    size: Size,
}
impl Drop for Stream {
    fn drop(&mut self) {
        unsafe {
            self.session.close();
            self.pool.close()
        }
    }
}
unsafe fn pump(ms: u64) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(ms) {
        let mut m: Msg = zeroed();
        while PeekMessageW(&mut m, NIL, 0, 0, 1) != 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        std::thread::sleep(Duration::from_millis(3));
    }
}
impl Stream {
    unsafe fn next_pixel(
        &self,
        dev: &Device,
        p: Point,
        shade: u8,
    ) -> Option<([u8; 4], Option<Vec<u8>>)> {
        assert!(p.x >= 0 && p.y >= 0);
        let mut f = Com::default();
        call!(self.pool,7,*mut P=>&mut f.0);
        if f.0.is_null() {
            return None;
        }
        let mut sz = Size::default();
        call!(f,8,*mut Size=>&mut sz);
        let sz = Size {
            i: sz.i.min(self.size.i),
            j: sz.j.min(self.size.j),
        };
        let observation = if p.x < sz.i && p.y < sz.j {
            let pixel: [u8; 4] = dev
                .region(&f, p.x as u32, p.y as u32, 1, 1)
                .try_into()
                .unwrap();
            let image =
                if pixel[0].abs_diff(shade) <= 1 && sz.i == self.size.i && sz.j == self.size.j {
                    Some(dev.pixels(&f, sz, sz.i as u32, sz.j as u32))
                } else {
                    None
                };
            Some((pixel, image))
        } else {
            None
        };
        f.close();
        observation
    }
    unsafe fn read(&self, dev: &Device, width: u32, height: u32) -> Vec<u8> {
        let mut last = None;
        for step in 0..80 {
            let mut f = Com::default();
            call!(self.pool,7,*mut P=>&mut f.0);
            if !f.0.is_null() {
                let mut sz = Size::default();
                call!(f,8,*mut Size=>&mut sz);
                if sz.i >= width as i32 && sz.j >= height as i32 {
                    let sz = Size {
                        i: sz.i.min(self.size.i),
                        j: sz.j.min(self.size.j),
                    };
                    last = Some(dev.pixels(&f, sz, width, height));
                }
                f.close();
            }
            if step >= 15 && last.is_some() {
                break;
            }
            pump(12)
        }
        last.expect("No composited frames")
    }
}
fn bmp(dir: &std::path::Path, name: &str, rows: &[Vec<u8>], width: u32) {
    let data = rows.concat();
    let h = -(data.len() as i32 / (4 * width as i32));
    let mut file = Vec::from(*b"BM");
    for v in [
        54 + data.len() as u32,
        0,
        54,
        40,
        width,
        h as u32,
        0x00200001,
        0,
        data.len() as u32,
        0,
        0,
        0,
        0,
    ] {
        file.extend(v.to_le_bytes());
    }
    file.extend(data);
    std::fs::write(dir.join(format!("{name}.bmp")), file).unwrap();
}
fn packed(x: i32, y: i32) -> isize {
    (x as u16 as isize) | ((y as u16 as isize) << 16)
}

thread_local! {static TRACE: std::cell::Cell<bool> = const {std::cell::Cell::new(false)};}
unsafe extern "system" fn tracing_proc(h: H, m: u32, w: usize, l: isize) -> isize {
    let trace = TRACE.get()
        && matches!(
            m,
            0x231 | 0x232 | 0x216 | 0x47 | WM_NCCALCSIZE | WM_SIZE | 0x8006
        );
    let sz = if trace && m == WM_NCCALCSIZE && l != 0 {
        Some(*(l as *const Rc))
    } else {
        None
    };
    let value = frame::proc(h, m, w, l);
    if trace {
        let mut win = Rc::default();
        GetWindowRect(h, &mut win);
        let sides = if let Some(r) = sz {
            let q = *(l as *const Rc);
            Some([q.l - r.l, q.t - r.t, r.r - q.r, r.b - q.b])
        } else {
            None
        };
        eprintln!(
            "trace msg={m:x} w={w} zoom={} raw={} client={} sides={sides:?} title_offset={}",
            IsZoomed(h),
            win.w(),
            client(h).w(),
            frame::top_inset(h)
        );
    }
    value
}
#[test]
#[ignore = "opt-in own window with OS composition only; no real documents"]
fn compositor() {
    unsafe {
        let old = SetThreadDpiAwarenessContext(-4isize as H);
        let dev = Device::new();
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("qa")
            .join(format!("caption-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        eprintln!("render evidence: {}", dir.display());
        let store = SessionStore::acquire(&dir).unwrap();
        let mut app = App::new(
            dir.clone(),
            store,
            Default::default(),
            Prefs::default(),
            true,
        );
        let class = "folio.Frame.Synthetic";
        let legacy = std::env::var_os("FOLIO_QA_OLD_CAPTION").is_some();
        assert!(init_class(
            class,
            if legacy { events::proc } else { tracing_proc },
            NIL,
            8
        ));
        let h = create(
            0x10,
            class,
            "folio caption test",
            0x02cf0000,
            Rc {
                l: 42,
                t: 66,
                r: 768,
                b: 415,
            },
            NIL,
            0,
        );
        assert!(!h.is_null());
        app.h = h;
        app.dpi = GetDpiForWindow(h);
        APP.with(|a| *a.borrow_mut() = Some(app));
        SetWindowPos(h, NIL, 0, 0, 0, 0, 0x37);
        assert!(APP.with(|a| a.borrow_mut().as_mut().unwrap().start()));
        ShowWindow(h, 4);
        UpdateWindow(h);
        pump(300);
        let get = api!(
            dll("dwmapi.dll"),
            "DwmGetWindowAttribute",
            unsafe extern "system" fn(H, u32, *mut Rc, u32) -> i32
        );
        let dpi = GetDpiForWindow(h);
        let width = px(176, dpi) as u32;
        let height = px(40, dpi) as u32;
        let mut all = vec![];
        let mut failures = Vec::new();
        let stationary = std::env::var_os("FOLIO_QA_STATIONARY").is_some();
        let quick = std::env::var_os("FOLIO_QA_QUICK").is_some();

        let mut cases = vec![
            (40020, false, true, 0),
            (40020, false, false, 0),
            (40019, false, true, 0),
        ];
        if std::env::var_os("FOLIO_QA_WIDE").is_some() {
            cases.extend([
                (40020, false, true, 910),
                (40019, false, true, 1266),
                (40020, false, true, 1576),
                (40019, false, true, 1856),
            ]);
        }
        cases.extend([
            (40020, true, true, 0),
            (40019, true, true, 0),
            (40019, true, false, 0),
            (40020, true, false, 0),
            (40019, false, false, 0),
        ]);
        let drag = std::env::var_os("FOLIO_QA_DRAG").is_some();
        if drag {
            // Replay the relevant geometry notifications against an actual maximized
            // HWND. This tests layout and DWM, not a physical input or shell snap.
            cases = vec![
                (40020, true, true, 0),
                (40020, false, true, -1),
                (40020, false, true, -2),
            ];
        }
        for (theme, max, active, width_request) in cases {
            if width_request == -1 {
                assert_ne!(IsZoomed(h), 0);
                TRACE.set(true);
                send(h, 0x231, 0, 0);
                ShowWindow(h, 9);
                pump(75);
                for j in 0..5 {
                    let mut shell_rect = Rc {
                        l: 120 + j * 12,
                        t: 92 + j * 10,
                        r: 1560 + j * 12,
                        b: 832 + j * 10,
                    };
                    send(h, 0x216, 0, (&mut shell_rect as *mut Rc) as isize);
                    SetWindowPos(
                        h,
                        NIL,
                        shell_rect.l,
                        shell_rect.t,
                        shell_rect.w(),
                        shell_rect.h(),
                        0x214,
                    );
                    pump(25);
                }
                let mut plain = Rc {
                    l: 0,
                    t: 0,
                    r: 1440,
                    b: 740,
                };
                send(h, WM_NCCALCSIZE, 0, (&mut plain as *mut Rc) as isize);
                eprintln!(
                    "simple WM_NCCALCSIZE: left={} right={} top={}",
                    plain.l,
                    1440 - plain.r,
                    plain.t
                );
                if plain.l <= 0 || 1440 - plain.r <= 0 || plain.t != 0 {
                    failures.push("simple NCCALCSIZE lost resize borders");
                }
            } else if width_request == -2 {
                send(h, 0x232, 0, 0);
                pump(145);
                TRACE.set(false);
            }
            if width_request < 0 {
                assert_eq!(IsZoomed(h), 0);
            }
            if max != (IsZoomed(h) != 0) {
                send(h, WM_SYSCOMMAND, if max { 0xf030 } else { 0xf120 }, 0);
            }
            let suffix = if width_request < 0 {
                format!("-drag{}", -width_request)
            } else if width_request != 0 {
                // Simulate a live resize sequence; only our synthetic HWND moves.
                let mut before = Rc::default();
                GetWindowRect(h, &mut before);
                send(h, 0x231, 0, 0);
                for step in 1..=6 {
                    let next = before.w() + (width_request - before.w()) * step / 6;
                    assert_ne!(SetWindowPos(h, NIL, 42, 66, next, 610, 0x214), 0);
                    pump(14);
                }
                send(h, 0x232, 0, 0);
                format!("-{width_request}")
            } else {
                String::new()
            };
            if active {
                SetActiveWindow(h);
            } else {
                SetActiveWindow(NIL);
            }
            if width_request >= 0 {
                send(h, WM_COMMAND, theme, 0);
                send(h, 0x86, active as usize, 0);
            }
            pump(265);
            let mut w = Rc::default();
            let mut e = Rc::default();
            let mut b = Rc::default();
            GetWindowRect(h, &mut w);
            ok(get(h, 9, &mut e, 16));
            ok(get(h, 5, &mut b, 16));
            let y = e.t + (b.b - b.t) / 2;
            let hit = |x| send(h, WM_NCHITTEST, 0, packed(x, y));
            let right = (0..px(50, dpi)).find(|gap| hit(e.r - gap - 1) == 20);
            let positions =
                [(8, 1), (9, 3), (20, 5)].map(|(key, i)| (key, w.l + b.l + i * b.w() / 6));
            let codes = positions.map(|(_, pos)| hit(pos));
            let z = [0, 1, 4, 8, 9, 10, 14, 18, 22, 30, 35, 38, 42]
                .map(|y| send(h, WM_NCHITTEST, 0, packed(e.r - 25, e.t + y)));
            eprintln!("vertical close hit={z:?}");
            eprintln!("{theme} max={max} active={} dpi={dpi} win={w:?} ext={e:?} btn={b:?} gap={} hit_gap={right:?} codes={codes:?} native={} inset={}",GetActiveWindow()==h,e.r-w.l-b.r,frame::native(h),frame::inset(h));
            if !legacy && (codes != [8, 9, 20] || right != Some(0)) {
                failures.push("native hit codes");
            }
            let route = api!(
                dll("dwmapi.dll"),
                "DwmDefWindowProc",
                unsafe extern "system" fn(H, u32, usize, isize, *mut isize) -> i32
            );
            let check = positions.map(|(_, pos)| {
                let l = packed(pos, y);
                let mut value = 0;
                let done = route(h, WM_NCHITTEST, 0, l, &mut value);
                let via_default = DefWindowProcW(h, WM_NCHITTEST, 0, l);
                (done, value, via_default)
            });
            eprintln!("DWM default and DefWindowProc={check:?}");
            if !legacy
                && check.map(|(done, code, _)| if done != 0 { code } else { 0 }) != [8, 9, 20]
            {
                failures.push("DWM did not recognize the caption");
            }
            let st = dev.open(h);
            {
                let wid = st.size.i as u32;
                let mut pt = Point::default();
                ClientToScreen(h, &mut pt);
                eprintln!("origin={pt:?} client={:?}", client(h));
                let hei = px(81, dpi) as u32;
                // Read all four physical corners, never a monitor. Preserve
                // only a 2x2 contact sheet of the outer 24 px of this blank HWND.
                let ht = st.size.j as u32;
                let frame = st.read(&dev, wid, ht);
                let sample = |x: u32, y: u32| 4 * (x + wid * y) as usize;
                let alpha = [(0, 0), (wid - 1, 0), (0, ht - 1), (wid - 1, ht - 1)]
                    .map(|(x, y)| frame[sample(x, y) + 3]);
                let inside = [(12, 12), (wid - 13, 12), (12, ht - 13), (wid - 13, ht - 13)]
                    .map(|(x, y)| frame[sample(x, y) + 3]);
                eprintln!("corner WGC alpha: visible_width={wid} max={max} edge={alpha:?} inset12={inside:?}");
                if !legacy
                    && (alpha.iter().any(|&a| (a > 230) != max) || inside.iter().any(|&a| a < 230))
                {
                    failures.push("window corner alpha");
                }
                let mut corners = Vec::with_capacity(48 * 48 * 4);
                for y in (0..24).chain(ht - 24..ht) {
                    for x in [0, wid - 24] {
                        let i = sample(x, y);
                        corners.extend_from_slice(&frame[i..i + 96]);
                    }
                }
                bmp(
                    &dir,
                    &format!("corners-{theme}-{max}-{active}{suffix}"),
                    &[corners],
                    48,
                );
                bmp(
                    &dir,
                    &format!("top-{theme}-{max}-{active}{suffix}"),
                    &[frame[..sample(0, hei)].to_vec()],
                    wid,
                );
            }
            eprintln!("source {:?}", st.size);
            let mut rows = vec![];
            let read = || {
                if stationary && max {
                    pump(70);
                    let moved = dev.open(h);
                    moved.read(&dev, width, height)
                } else {
                    st.read(&dev, width, height)
                }
            };

            let stationary = stationary && (!drag || width_request == -2);
            let place = |pos: i32, py: i32| {
                if stationary {
                    let mut pt = Point::default();
                    assert!(GetCursorPos(&mut pt) != 0);
                    SetWindowPos(h, NIL, pt.x - (pos - w.l), pt.y - (py - w.t), 0, 0, 0x211);
                    pump(55);
                    let l = packed(pt.x, pt.y);
                    let c = send(h, WM_NCHITTEST, 0, l);
                    if matches!(c, 8 | 9 | 20) {
                        send(h, 0xa0, c as _, l);
                        pump(35);
                        send(h, 0xa0, c as _, l);
                    }
                    eprintln!("resting cursor: own-window hit={c}, max={}", IsZoomed(h));
                }
            };
            redraw(h);
            UpdateWindow(h);
            rows.push(read());
            for (k, p) in positions {
                let _ = hit(p);
                if !legacy {
                    send(h, 0x20, h as usize, ((0xa0 << 16) | k) as isize);
                }
                if stationary && !legacy {
                    place(p, y);
                } else if legacy && k != 9 {
                    send(h, WM_MOUSEMOVE, 0, packed(p - w.l, y - w.t));
                } else {
                    send(h, 0xa0, k, packed(p, y));
                    send(h, 0x2a0, k, packed(p, y));
                    place(p, y);
                }
                redraw(h);
                UpdateWindow(h);
                rows.push(read());
            }
            place(w.r + 64, w.t + 80);
            send(h, 0x2a2, 0, 0);
            send(h, WM_MOUSELEAVE, 0, 0);
            send(h, WM_MOUSEMOVE, 0, packed(90, 145));
            place(w.l + 90, w.t + 145);
            redraw(h);
            UpdateWindow(h);
            rows.push(read());
            if !legacy && stationary {
                place(positions[2].1, y);
            } else if !legacy {
                let _ = hit(positions[2].1);
                send(h, 0xa0, 20, packed(positions[2].1, y));
                send(h, 0x2a0, 20, packed(positions[2].1, y));
                place(positions[2].1, y);
            } else {
                send(h, WM_MOUSEMOVE, 0, packed(positions[2].1 - w.l, y - w.t));
            }
            redraw(h);
            UpdateWindow(h);
            rows.push(read());
            place(w.r + 64, w.t + 80);
            send(h, 0x2a2, 0, 0);
            send(h, WM_MOUSELEAVE, 0, 0);
            redraw(h);
            UpdateWindow(h);
            rows.push(read());
            if stationary {
                SetWindowPos(h, NIL, w.l, w.t, 0, 0, 0x211);
            }
            let red = |row: &Vec<u8>| {
                row.chunks_exact(4)
                    .filter(|c| c[2] > 140 && c[1] < 105 && c[0] < 105)
                    .count()
            };
            eprintln!("red={:?}", rows.iter().map(red).collect::<Vec<_>>());
            if stationary && !legacy {
                let edge = |row: &[u8]| {
                    row.chunks_exact(width as usize * 4)
                        .map(|line| {
                            line.chunks_exact(4)
                                .rev()
                                .take_while(|c| !(c[2] > 140 && c[1] < 105 && c[0] < 105))
                                .count()
                        })
                        .min()
                        .unwrap()
                };
                let padding = [edge(&rows[3]), edge(&rows[5])];
                eprintln!("physical hover edge: visible_width={} max={max} system_outline_or_gap_px={padding:?}",e.w());
                if padding.iter().any(|&px| px > usize::from(!max)) {
                    failures.push("caption hover did not reach the visible frame");
                }
            }
            if red(&rows[4]) > 40 || red(&rows[6]) > 40 {
                failures.push("stranded hover");
            }
            bmp(
                &dir,
                &format!("{theme}-{max}-{active}{suffix}"),
                &rows,
                width,
            );
            all.extend(rows);
            if quick && (max || legacy) {
                break;
            }
        }
        bmp(&dir, "all", &all, width);
        DestroyWindow(h);
        APP.with(|a| a.borrow_mut().take());
        SetThreadDpiAwarenessContext(old);
        assert!(failures.is_empty(), "{failures:?}");
    }
}

thread_local! {
    static MODAL_TICKS: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
    static MODAL_EVIDENCE: std::cell::RefCell<Option<std::thread::Result<()>>> =
        const { std::cell::RefCell::new(None) };
}
unsafe extern "system" fn capture_save_prompt(owner: H, _m: u32, timer: usize, _time: u32) {
    let class = wide("#32770");
    let title = wide("folio");
    let mut h = NIL;
    loop {
        h = FindWindowExW(NIL, h, class.as_ptr(), title.as_ptr());
        if h.is_null() {
            if MODAL_TICKS.with(|n| {
                n.set(n.get() + 1);
                n.get()
            }) >= 40
            {
                // Quit this isolated test thread's modal loop, not the user's app.
                KillTimer(owner, timer);
                PostQuitMessage(0);
            }
            return;
        }
        let mut pid = 0;
        if GetWindowThreadProcessId(h, &mut pid) != 0
            && pid == std::process::id()
            && GetWindow(h, 4) == owner
            && IsWindowVisible(h) != 0
        {
            break;
        }
    }
    KillTimer(owner, timer);
    let result = std::panic::catch_unwind(|| {
        let parent = frame::bounds(owner).expect("visible owner bounds");
        let b = frame::bounds(h).expect("visible dialog bounds");
        assert!((b.l + b.r - parent.l - parent.r).abs() <= 2);
        assert!((b.t + b.b - parent.t - parent.b).abs() <= 2);
        let dev = Device::new();
        let stream = dev.open_fixture(h, owner);
        let w = stream.size.i as u32;
        let ht = stream.size.j as u32;
        let pixels = stream.read(&dev, w, ht);
        let sample = |x: u32, y: u32| {
            let i = (y * w + x) as usize * 4;
            <[u8; 4]>::try_from(&pixels[i..i + 4]).unwrap()
        };
        let corner = [
            sample(0, 0),
            sample(w - 1, 0),
            sample(0, ht - 1),
            sample(w - 1, ht - 1),
        ];
        let center = sample(w / 2, 19);
        let foot = sample(w / 2, ht - 10);
        eprintln!("save modal WGC {w}×{ht}: corner={corner:?} top={center:?} footer={foot:?}");
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("qa");
        std::fs::create_dir_all(&dir).unwrap();
        bmp(&dir, "modal-wgc", &[pixels], w);
        assert!(
            corner.iter().all(|p| p[3] < 248),
            "Composed modal corners are not round"
        );
        assert_eq!(center, [43, 43, 43, 255], "wrong rendered modal surface");
        assert_eq!(foot, [32, 32, 32, 255], "wrong rendered modal footer");
    });
    MODAL_EVIDENCE.with(|e| *e.borrow_mut() = Some(result));
    post(h, WM_CLOSE, 0, 0);
}

#[test]
#[ignore = "opt-in own synthetic composed save prompt; no display capture or user files"]
fn save_prompt_compositor() {
    unsafe {
        use crate::dialogs::save_prompt::{self, Answer};
        let old = SetThreadDpiAwarenessContext(-4isize as H);
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("qa")
            .join(format!("save-frame-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = App::new(
            dir.clone(),
            SessionStore::acquire(&dir).unwrap(),
            Default::default(),
            Prefs::default(),
            true,
        );
        let kind = "folio.Save.Synthetic";
        assert!(init_class(kind, frame::proc, NIL, 0));
        let work = monitor(Point { x: 80, y: 80 });
        let l = work.l + 28;
        let t = work.t + 28;
        let h = create(
            0x08000080,
            kind,
            "folio save test",
            0x02cf0000,
            Rc {
                l,
                t,
                r: l + 740,
                b: t + 410,
            },
            NIL,
            0,
        );
        assert!(!h.is_null());
        app.h = h;
        app.dpi = GetDpiForWindow(h);
        app.prefs.theme = 2;
        APP.with(|a| *a.borrow_mut() = Some(app));
        assert!(APP.with(|a| a.borrow_mut().as_mut().unwrap().start()));
        ShowWindow(h, 4);
        UpdateWindow(h);
        pump(70);
        let timer = 77;
        assert_ne!(SetTimer(h, timer, 90, capture_save_prompt as H), 0);
        let answer = save_prompt::confirm(h, "выв.txt", true, true);
        KillTimer(h, timer);
        DestroyWindow(h);
        APP.with(|a| a.borrow_mut().take());
        SetThreadDpiAwarenessContext(old);
        assert_eq!(answer, Answer::Cancel);
        if let Err(err) = MODAL_EVIDENCE
            .with(|e| e.borrow_mut().take())
            .expect("No own modal captured")
        {
            std::panic::resume_unwind(err);
        }
    }
}

#[path = "modal_scene.rs"]
mod modal_scene;

#[path = "settings_backdrop.rs"]
mod settings_backdrop;
