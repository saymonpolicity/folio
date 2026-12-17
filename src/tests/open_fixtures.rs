pub const SIZES: [usize; 3] = [300 * 1024, 900 * 1024, 5 * 1024 * 1024];
pub const LARGE_SIZES: [usize; 3] = [20 * 1024 * 1024, 50 * 1024 * 1024, 100 * 1024 * 1024];
pub const STYLES: [&str; 3] = ["rows", "paragraphs", "unbroken"];
const MARKER: &str = "Ёжик 😀 Line and Cyrillic ";

/// Exactly "size" input bytes; fill the final partial group with ASCII without
/// splitting a UTF-8 sequence or UTF-16 pair, keeping file shapes predictable.
pub fn fixture(size: usize, style: &str, utf16: bool) -> (String, Vec<u8>) {
    let line = match style {
        "rows" => MARKER.repeat(2) + "\n",
        "paragraphs" => MARKER.repeat(320) + "\n",
        _ => MARKER.replace(' ', ""),
    };
    let (mut raw, remainder) = if utf16 {
        let units = size / 2 - 1;
        let factor = line.encode_utf16().count();
        (line.repeat(units / factor), units % factor)
    } else {
        (line.repeat(size / line.len()), size % line.len())
    };
    raw.extend(std::iter::repeat_n('x', remainder));
    let expected = raw.replace('\n', "\r\n");
    let bytes = if utf16 {
        std::iter::once(0xfeffu16)
            .chain(raw.encode_utf16())
            .flat_map(u16::to_le_bytes)
            .collect()
    } else {
        raw.into_bytes()
    };
    assert_eq!(bytes.len(), size);
    (expected, bytes)
}
