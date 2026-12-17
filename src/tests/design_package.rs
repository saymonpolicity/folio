//! Optional read-only validation for the local package analysed in docs/REA.md.
//! The release does not link this test. It never opens a user's documents or
//! starts Microsoft Notepad. Narrow pattern matches, not a general XAML decoder.
use std::{env, fs, path::Path};

fn u32_at(bytes: &[u8], off: usize) -> usize {
    u32::from_le_bytes(bytes[off..off + 4].try_into().unwrap()) as usize
}
struct Xbf {
    names: Vec<String>,
    stream: Vec<u8>,
}
impl Xbf {
    fn read(dir: &Path, name: &str) -> Self {
        let p = dir.join(format!("{name}.xbf"));
        let meta = fs::symlink_metadata(&p).unwrap();
        assert!(meta.is_file() && meta.len() <= 1 << 20);
        let data = fs::read(&p).unwrap();
        assert_eq!(&data[..4], b"XBF\0");
        assert_eq!((u32_at(&data, 12), u32_at(&data, 16)), (2, 1));
        let node_root = 12 + u32_at(&data, 4);
        assert_eq!(node_root + u32_at(&data, 8), data.len());
        let mut offset = 12 + u32_at(&data, 20);
        let count = u32_at(&data, offset);
        assert!(count < 4096);
        offset += 4;
        let mut names = Vec::with_capacity(count);
        for _ in 0..count {
            let len = u32_at(&data, offset);
            offset += 4;
            let end = offset + 2 * len;
            assert!(end + 2 <= node_root);
            let utf16: Vec<_> = data[offset..end]
                .chunks_exact(2)
                .map(|x| u16::from_le_bytes([x[0], x[1]]))
                .collect();
            names.push(String::from_utf16(&utf16).unwrap());
            assert_eq!(&data[end..end + 2], &[0, 0]);
            offset = end + 2;
        }
        let stream = node_root + 4 + 8 * u32_at(&data, node_root);
        println!(
            "{name}.xbf: {} bytes, {} strings, nodes @ {}",
            data.len(),
            count,
            stream
        );
        Self {
            names,
            stream: data[stream..].to_vec(),
        }
    }
    fn key(&self, name: &str) -> [u8; 2] {
        let n = self
            .names
            .iter()
            .position(|s| s == name)
            .unwrap_or_else(|| panic!("Missing key {name}"));
        (n as u16).to_le_bytes()
    }
    fn property(id: u16, values: &[f32]) -> Vec<u8> {
        let mut data = vec![0x1a];
        data.extend(id.to_le_bytes());
        data.push(match values.len() {
            1 => 3,
            4 => 6,
            _ => unreachable!(),
        });
        for v in values {
            data.extend(v.to_le_bytes());
        }
        data
    }
    fn check(&self, label: &str, pattern: &[u8]) {
        let off = self
            .stream
            .windows(pattern.len())
            .position(|xs| xs == pattern)
            .unwrap_or_else(|| panic!("UI evidence changed: {label}"));
        println!("  @+{off}: {label}");
    }
    fn number(&self, key: &str, value: f32) {
        let mut probe = vec![0x15, 0x34, 0x80, 3];
        probe.extend(value.to_le_bytes());
        probe.extend([0x21, 0x0a, 0x05]);
        probe.extend(self.key(key));
        self.check(&format!("{key}={value}"), &probe);
    }
    fn named(&self, name: &str, body: &[u8]) {
        let mut probe = vec![0x0d, 5];
        probe.extend(self.key(name));
        probe.extend(body);
        self.check(name, &probe);
    }
}
#[test]
#[ignore = "Only for a readable local WindowsNotepad 11.2609.11.0; see docs/REA.md"]
fn controls_and_metrics() {
    let dir = env::var_os("NOTEPAD_XBF_DIR").expect("NOTEPAD_XBF_DIR is required");
    let read = |name| Xbf::read(Path::new(&dir), name);
    let num = |id, n| Xbf::property(id, &[n]);
    let p = Xbf::property;
    read("MainMenuBar").number("MainMenuBarHeight", 32.);
    let page = read("NotepadSettingsPage");
    page.number("WidePageThresholdWidth", 958.);
    page.number("MediumPageThresholdWidth", 646.);
    page.check("settings title size 40", &num(0x8310, 40.));
    page.check("settings column spacing 56", &num(0x87c9, 56.));
    // XBF stores the named nodes and literal duration as UTF-16.
    let mut previous = 0;
    for k in [
        "FontSettingSection",
        "OpenFileSettingSection",
        "GhostFileSettingSection",
        "RecentFilesSettingSection",
        "SpellCheckHeader",
        "SpellCheckSettingControl",
    ] {
        let mut seq = vec![0x0d, 5];
        seq.extend(page.key(k));
        let offset = page
            .stream
            .windows(seq.len())
            .position(|p| p == seq)
            .unwrap();
        assert!(offset > previous);
        previous = offset;
        println!("  @+{offset}: {k}");
    }
    for (from, to, duration, property) in [
        (0., 1., "0:0:0.50", "Opacity"),
        (1., 0., "0:0:0.24", "Opacity"),
        (-50., 0., "0:0:0.32", "X"),
        (0., -50., "0:0:0.32", "X"),
    ] {
        let mut probe = vec![0x1a, 0x07, 0x83, 5];
        probe.extend(page.key(property));
        probe.extend(num(0x816e, from));
        probe.extend(num(0x816f, to));
        probe.extend([0x1b, 0x09, 0x81, 0x09, 8, 0, 0, 0]);
        probe.extend(duration.encode_utf16().flat_map(u16::to_le_bytes));
        page.check(
            &format!("{property}: {from} to {to} over {duration}"),
            &probe,
        );
    }
    let spell = read("SpellCheckSettingSection");
    spell.named("SpellCheckSwitch", &num(0x8191, 0.));
    let mut icon = num(0x8354, 16.);
    icon.extend([0x1a, 0x57, 0x83, 5]);
    icon.extend(spell.key("\u{f87b}"));
    spell.check("Spelling F87B, size 16", &icon);
    let format_cell = read("StatusBarFormattingItem");
    for key in [
        "ContentButton",
        "ContentTextBlock",
        "ActiveState",
        "DisabledState",
    ] {
        format_cell.named(key, &[]);
    }
    format_cell.check("format button min-height 28", &num(0x8190, 28.));
    format_cell.check(
        "format button padding 6,0,6,0",
        &p(0x822d, &[6., 0., 6., 0.]),
    );
    let root = read("StatusBar");
    root.named(
        "RootGrid",
        &[num(0x8189, 32.), p(0x8698, &[16., 0., 16., 0.])].concat(),
    );
    root.named(
        "WideState",
        &[vec![0x13, 0x17, 0x86, 0x14, 0xf5, 0x82], num(0x8619, 500.)].concat(),
    );
    for k in [
        "LineColumnItem",
        "CharacterItem",
        "FormattingItem",
        "ZoomItem",
        "EolItem",
        "EncodingItem",
    ] {
        root.key(k);
    }
    let item = read("StatusBarItem");
    item.named(
        "SeparatorRect",
        &[
            num(0x8199, 1.),
            num(0x8189, 16.),
            p(0x818d, &[0., 0., 8., 0.]),
        ]
        .concat(),
    );
    item.check("status label size 12", &num(0x8310, 12.));
    let search = read("FindReplaceDialog");
    search.key("SlimState");
    search.check("field minimum width 120", &num(0x8191, 120.));
    search.check(
        "replace row margin 41,8,0,0",
        &p(0x818d, &[41., 8., 0., 0.]),
    );
    search.check("row gap 10", &num(0x87c9, 10.));
    let formatting = read("FormattingToolbar");
    for k in [
        "TextHeader",
        "BulletedList",
        "IncreaseIndentText",
        "DecreaseIndentText",
        "InsertTableText",
        "InsertImageViaLink",
    ] {
        formatting.key(k);
    }
    formatting.check("toolbar icon size 14", &num(0x8354, 14.));
    formatting.check("toolbar minimum height 32", &num(0x8190, 32.));
    let tabs = read("TabsBarResourceDictionary");
    tabs.key("SemiBold");
    tabs.key("ModifiedIndicator");
    tabs.named(
        "LeftRadiusRenderArc",
        &[num(0x8199, 4.), num(0x8189, 4.)].concat(),
    );
    tabs.named(
        "RightRadiusRenderArc",
        &[
            vec![0x1a, 0x59, 0x83, 4, 2, 0, 0, 0],
            num(0x8199, 4.),
            num(0x8189, 4.),
        ]
        .concat(),
    );
}
