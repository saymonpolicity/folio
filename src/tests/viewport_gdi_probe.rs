//! Feasibility probe only: actual Win32 raster of the first viewport of a fully
//! decoded document. It deliberately does not implement editing, scrolling,
//! paragraph-level bidi, undo, IME, accessibility or screen presentation.
#![allow(dead_code)]
#[path = "open_fixtures.rs"]
mod fixtures;
#[path = "../src/storage.rs"]
mod storage;
use std::{ffi::c_void,fs,path::PathBuf,ptr::null_mut as nil,time::Instant};
type H=*mut c_void;
#[repr(C)] struct Rect{l:i32,t:i32,r:i32,b:i32}
#[repr(C)] struct Info {
 size:u32,width:i32,height:i32,planes:u16,bit_count:u16,compression:u32,
 size_image:u32,x:i32,y:i32,used:u32,important:u32,
}
#[link(name="gdi32")]
extern "system" {
 fn CreateCompatibleDC(dc:H)->H;
 fn CreateDIBSection(dc:H,info:*const Info,kind:u32,bits:*mut H,section:H,offset:u32)->H;
 fn CreateFontW(h:i32,w:i32,e:i32,o:i32,weight:i32,it:u32,un:u32,st:u32,charset:u32,
                    out:u32,clip:u32,quality:u32,pitch:u32,face:*const u16)->H;
 fn SelectObject(dc:H,o:H)->H;
 fn DeleteObject(o:H)->i32;
 fn DeleteDC(dc:H)->i32;
 fn SetBkMode(dc:H,mode:i32)->i32;
 fn SetTextColor(dc:H,color:u32)->u32;
 fn GdiFlush()->i32;
}
#[link(name="user32")] extern "system" {
 fn DrawTextW(dc:H,text:*const u16,n:i32,r:*mut Rect,flags:u32)->i32;
}
fn cap(s:&str)->&str {
 let max=s.floor_char_boundary(s.len().min(12*1024));
 let mut end=s[..max].match_indices('\n').nth(71).map_or(max,|(i,_)| i+1);
 if end>0 && s.as_bytes().get(end-1)==Some(&b'\r') && s.as_bytes().get(end)==Some(&b'\n'){end-=1;}
 &s[..end]
}
fn ms(t:Instant)->f64 {t.elapsed().as_secs_f64()*1000.}
fn p(v:&mut [f64])->(f64,f64){v.sort_by(f64::total_cmp);(v[v.len()/2],v[v.len()-1])}
fn main(){
 let d=PathBuf::from(std::env::args_os().nth(1).expect("isolated test directory"));
 assert!(d.is_absolute());fs::create_dir(&d).unwrap();
 let f=d.join("viewport.txt");
 const W:i32=960; const HGT:i32=570;
 let (dc,bitmap,raw,oldfont,oldbmp,font)=unsafe{
  let dc=CreateCompatibleDC(nil());assert!(!dc.is_null());
  let info=Info{size:40,width:W,height:-HGT,planes:1,bit_count:32,compression:0,
                size_image:0,x:0,y:0,used:0,important:0};
  let mut raw=nil();let bmp=CreateDIBSection(dc,&info,0,&mut raw,nil(),0);
  assert!(!raw.is_null()&&!bmp.is_null());
  let oldbmp=SelectObject(dc,bmp);
  let face:Vec<u16>="Consolas".encode_utf16().chain(Some(0)).collect();
  let font=CreateFontW(-18,0,0,0,400,0,0,0,1,0,0,5,0,face.as_ptr());
  assert!(!font.is_null());let oldfont=SelectObject(dc,font);
  SetBkMode(dc,1);SetTextColor(dc,0);
  (dc,bmp,raw,oldfont,oldbmp,font)
 };
 for size in [921600,5*1024*1024,50*1024*1024] {
  for shape in ["rows","unbroken"] {
   let (_,input)=fixtures::fixture(size,shape,false);
   fs::write(&f,&input).unwrap();drop(input);
   let (mut reads,mut plan,mut paint,mut total)=(vec![],vec![],vec![],vec![]);
   for _ in 0..5 {
    let all=Instant::now();let t=Instant::now();
    let document=storage::open(&f).unwrap();let read=ms(t);
    let t=Instant::now();let visible=cap(&document.text).encode_utf16().collect::<Vec<_>>();
    let planned=ms(t);let t=Instant::now();let px=unsafe{
     std::ptr::write_bytes(raw.cast::<u8>(),0xff,(W*HGT*4) as usize);
     let mut rect=Rect{l:20,t:0,r:W-20,b:HGT};
     let h=DrawTextW(dc,visible.as_ptr(),visible.len() as i32,&mut rect,0x10|0x40|0x800|0x2000);
     assert!(h>0);GdiFlush();
     std::slice::from_raw_parts(raw.cast::<u32>(), (W*HGT) as usize)
    };
    let rendered=ms(t);let duration=ms(all);
    assert!(px.iter().skip(W as usize).any(|p| p & 0xffffff != 0xffffff));
    reads.push(read);plan.push(planned);paint.push(rendered);total.push(duration);
   }
   println!("bytes={size} shape={shape} decode_ms={:?} plan_ms={:?} dib_raster_ms={:?} total_ms={:?}",
     p(&mut reads),p(&mut plan),p(&mut paint),p(&mut total));
  }
 }
 unsafe{SelectObject(dc,oldfont);SelectObject(dc,oldbmp);DeleteObject(font);DeleteObject(bitmap);DeleteDC(dc);}
}
