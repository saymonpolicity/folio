//! Generate only our icon, version and manifest as a resource-only x64 COFF
//! object, so this native application needs neither rc.exe nor a crate/network.
//! Format: learn.microsoft.com/windows/win32/debug/pe-format
use std::{collections::BTreeMap, env, fs, path::PathBuf};
fn word(v: &mut Vec<u8>, value: u16) {
    v.extend(value.to_le_bytes());
}
fn dword(v: &mut Vec<u8>, value: u32) {
    v.extend(value.to_le_bytes());
}
fn patch(v: &mut [u8], offset: usize, value: u32) {
    v[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}
fn align(v: &mut Vec<u8>) {
    while v.len() % 4 != 0 {
        v.push(0)
    }
}
fn wide(v: &mut Vec<u8>, s: &str) {
    for c in s.encode_utf16().chain(Some(0)) {
        word(v, c)
    }
}
fn version_block(name: &str, value: &[u8], string: bool, children: Vec<Vec<u8>>) -> Vec<u8> {
    let mut v = vec![];
    word(&mut v, 0);
    word(
        &mut v,
        (if string { value.len() / 2 } else { value.len() }) as u16,
    );
    word(&mut v, string as u16);
    wide(&mut v, name);
    align(&mut v);
    v.extend(value);
    for child in children {
        align(&mut v);
        v.extend(child);
    }
    let n = (v.len() as u16).to_le_bytes();
    v[..2].copy_from_slice(&n);
    v
}
fn version() -> Vec<u8> {
    let strings = [
        ("FileDescription", "folio"),
        ("FileVersion", "0.2.11"),
        ("OriginalFilename", "folio.exe"),
        ("ProductName", "folio"),
        ("ProductVersion", "0.2.11"),
    ]
    .into_iter()
    .map(|(k, s)| {
        let mut v = vec![];
        wide(&mut v, s);
        version_block(k, &v, true, vec![])
    })
    .collect();
    let string_info = version_block(
        "StringFileInfo",
        &[],
        true,
        vec![version_block("040904B0", &[], true, strings)],
    );
    let vars = version_block(
        "VarFileInfo",
        &[],
        true,
        vec![version_block(
            "Translation",
            &[9, 4, 0xb0, 4],
            false,
            vec![],
        )],
    );
    let mut fixed = vec![];
    for n in [
        0xfeef04bd, 0x10000, 2, 0xb0000, 2, 0xb0000, 63, 0, 0x40004, 1, 0, 0, 0,
    ] {
        dword(&mut fixed, n);
    }
    version_block("VS_VERSION_INFO", &fixed, false, vec![string_info, vars])
}
// Original lined pad. Pixel coverage sampled at 4x so small Explorer and
// title-bar icons remain legible at fractional display scaling.
fn icon(size: u32) -> Vec<u8> {
    let mask_stride = size.div_ceil(32) * 4;
    let mut v = vec![];
    for n in [
        40,
        size,
        size * 2,
        0x00200001,
        0,
        size * size * 4,
        0,
        0,
        0,
        0,
    ] {
        dword(&mut v, n);
    }
    let mut mask = vec![0; (mask_stride * size) as usize];
    for y in (0..size).rev() {
        for x in 0..size {
            let mut color = [0u32; 4];
            for sy in 0..4 {
                for sx in 0..4 {
                    let u = ((x * 4 + sx) as f32 + 0.5) * 8. / size as f32;
                    let v = ((y * 4 + sy) as f32 + 0.5) * 8. / size as f32;
                    let dx = (u - u.clamp(6.8, 25.2)).abs();
                    let dy = (v - v.clamp(5.5, 27.5)).abs();
                    let ring = (0..4).any(|i| (u - (8.5 + 5. * i as f32)).abs() < 1.1)
                        && (0.8..6.7).contains(&v);
                    let ruled = (8.4..23.6).contains(&u)
                        && (0..4).any(|i| (v - (13.4 + 3.95 * i as f32)).abs() < 0.72);
                    let rgb = if ring {
                        [209, 192, 164]
                    } else if dx * dx + dy * dy > 9. {
                        continue;
                    } else if v < 9.2 {
                        [235, 140, 37]
                    } else if dx * dx + dy * dy > 4.4 {
                        [211, 164, 95]
                    } else if ruled {
                        [208, 169, 118]
                    } else {
                        [255, 247, 230]
                    };
                    for i in 0..3 {
                        color[i] += rgb[i]
                    }
                    color[3] += 1;
                }
            }
            let n = color[3];
            if n == 0 {
                mask[((size - 1 - y) * mask_stride + x / 8) as usize] |= 0x80 >> (x % 8);
            }
            for c in color.iter().take(3) {
                v.push((c / n.max(1)) as u8)
            }
            v.push(((255 * n + 8) / 16) as u8);
        }
    }
    v.extend(mask);
    v
}

type Files = BTreeMap<u32, BTreeMap<u32, Vec<u8>>>;
fn resources() -> Files {
    let mut r = Files::new();
    let sizes = [16u32, 20, 24, 32, 40, 48, 64];
    let mut group = vec![];
    word(&mut group, 0);
    word(&mut group, 1);
    word(&mut group, sizes.len() as u16);
    for (i, size) in sizes.into_iter().enumerate() {
        let id = (i + 1) as u32;
        let dib = icon(size);
        group.extend([size as u8, size as u8, 0, 0]);
        word(&mut group, 1);
        word(&mut group, 32);
        dword(&mut group, dib.len() as u32);
        word(&mut group, id as u16);
        r.entry(3).or_default().insert(id, dib);
    }
    r.entry(14).or_default().insert(1, group);
    r.entry(16).or_default().insert(1, version());
    r.entry(24)
        .or_default()
        .insert(1, include_bytes!("folio.manifest").to_vec());
    r
}
fn directory(v: &mut Vec<u8>, count: usize) -> usize {
    let base = v.len();
    v.resize(base + 16 + 8 * count, 0);
    v[base + 14..base + 16].copy_from_slice(&(count as u16).to_le_bytes());
    base
}
fn child(v: &mut Vec<u8>, dir: usize, index: usize, id: u32, count: usize) -> usize {
    let p = dir + 16 + 8 * index;
    let offset = directory(v, count);
    patch(v, p, id);
    // Only the high bit marks a directory; the low 31 bits are the relative offset.
    patch(v, p + 4, 0x8000_0000 | offset as u32);
    offset
}
fn object(r: Files) -> Vec<u8> {
    let mut data = vec![];
    let root = directory(&mut data, r.len());
    let mut leaves = vec![];
    for (j, (kind, files)) in r.into_iter().enumerate() {
        let ty = child(&mut data, root, j, kind, files.len());
        for (k, (id, blob)) in files.into_iter().enumerate() {
            let lang = child(&mut data, ty, k, id, 1);
            patch(&mut data, lang + 16, if kind == 16 { 0x409 } else { 0 });
            leaves.push((lang + 20, blob));
        }
    }
    let mut reloc = vec![];
    let mut payload = vec![];
    let table_end = data.len() + leaves.len() * 16;
    for (offset, blob) in leaves {
        let pos = data.len() as u32;
        patch(&mut data, offset, pos);
        dword(&mut data, (table_end + payload.len()) as u32);
        dword(&mut data, blob.len() as u32);
        dword(&mut data, 0);
        dword(&mut data, 0);
        dword(&mut reloc, pos);
        dword(&mut reloc, 0);
        word(&mut reloc, 3); // IMAGE_REL_AMD64_ADDR32NB
        payload.extend(blob);
        align(&mut payload);
    }
    data.extend(payload);
    let mut v = vec![];
    word(&mut v, 0x8664);
    word(&mut v, 1);
    dword(&mut v, 0);
    dword(&mut v, (60 + data.len() + reloc.len()) as u32);
    dword(&mut v, 1);
    dword(&mut v, 0);
    v.extend(b".rsrc\0\0\0");
    for n in [0, 0, data.len() as u32, 60, 60 + data.len() as u32, 0] {
        dword(&mut v, n)
    }
    word(&mut v, (reloc.len() / 10) as u16);
    word(&mut v, 0);
    dword(&mut v, 0x40300040);
    assert_eq!(v.len(), 60);
    v.extend(data);
    v.extend(reloc);
    v.extend(b".rsrc\0\0\0");
    dword(&mut v, 0);
    word(&mut v, 1);
    word(&mut v, 0);
    v.extend([3, 0]);
    dword(&mut v, 4);
    v
}
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=folio.manifest");
    let path = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("folio-ui.obj");
    fs::write(&path, object(resources())).expect("write Win32 resources");
    println!("cargo:rustc-link-arg-bin=folio={}", path.display());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resource_directory_resolves_the_embedded_manifest() {
        let obj = object(resources());
        let read = |base: &[u8], i: usize| {
            u32::from_le_bytes(base[i..i + 4].try_into().unwrap())
        };
        // One COFF section header follows the 20-byte COFF file header.
        let start = read(&obj, 40) as usize;
        let tree = &obj[start..start + read(&obj, 36) as usize];
        let find = |dir: usize, id: u32| {
            let count = u16::from_le_bytes(tree[dir + 14..dir + 16].try_into().unwrap());
            (0..usize::from(count))
                .map(|i| dir + 16 + i * 8)
                .find(|&entry| read(tree, entry) == id)
                .map(|entry| read(tree, entry + 4))
                .expect("resource entry")
        };
        let directory = |entry: u32| {
            assert_ne!(entry & 0x8000_0000, 0);
            let offset = (entry & 0x7fff_ffff) as usize;
            assert!(offset < tree.len(), "resource subdirectory outside of section");
            offset
        };
        let kind = directory(find(0, 24));
        let name = directory(find(kind, 1));
        let lang = find(name, 0) as usize;
        let data = read(tree, lang) as usize;
        let len = read(tree, lang + 4) as usize;
        assert_eq!(&tree[data..data + len], include_bytes!("folio.manifest"));
    }
}