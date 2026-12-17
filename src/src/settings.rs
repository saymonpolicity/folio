//! Local preferences are separate from the versioned, locked draft snapshot.
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
#[derive(Clone, Debug)]
pub struct Prefs {
    pub theme: u8,
    pub face: String,
    pub size: i32,
    pub bold: bool,
    pub italic: bool,
    pub wrap: bool,
    pub formatting: bool,
    pub spelling: bool,
    pub status: bool,
    pub restore: bool,
    pub tabs: bool,
    pub recent: bool,
    pub zoom: u32,
    pub recent_files: Vec<PathBuf>,
    pub window: Option<[i32; 4]>,
    pub maximized: bool,
    pub match_case: bool,
    pub cycle: bool,
}
impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: 0,
            face: "Consolas".into(),
            size: 11,
            bold: false,
            italic: false,
            wrap: true,
            formatting: true,
            spelling: false,
            status: true,
            restore: true,
            tabs: true,
            recent: true,
            zoom: 100,
            recent_files: vec![],
            window: None,
            maximized: false,
            match_case: false,
            cycle: true,
        }
    }
}
impl Prefs {
    pub fn add_recent(&mut self, p: &Path) {
        if !self.recent {
            return;
        }
        self.recent_files.retain(|x| x != p);
        self.recent_files.insert(0, p.to_owned());
        self.recent_files.truncate(10)
    }
    pub fn load(root: &Path) -> Self {
        let mut s = Self::default();
        let file = root.join("settings.ini");
        if fs::metadata(&file).is_ok_and(|m| m.len() > 80_000) {
            return s;
        }
        if let Ok(raw) = fs::read_to_string(&file) {
            for line in raw.lines() {
                if let Some((key, v)) = line.split_once('=') {
                    let yes = v == "1";
                    match key {
                        "theme" => s.theme = v.parse::<u8>().unwrap_or(0).min(2),
                        "face" if !v.trim().is_empty() && v.encode_utf16().count() < 32 => {
                            s.face = v.to_string()
                        }
                        "size" => s.size = v.parse::<i32>().unwrap_or(11).clamp(6, 96),
                        "bold" => s.bold = yes,
                        "italic" => s.italic = yes,
                        "wrap" => s.wrap = yes,
                        "formatting" => s.formatting = yes,
                        "spelling" => s.spelling = yes,
                        "status" => s.status = yes,
                        "restore" => s.restore = yes,
                        "tabs" => s.tabs = yes,
                        "recent" => s.recent = yes,
                        "maximized" => s.maximized = yes,
                        "case" => s.match_case = yes,
                        "cycle" => s.cycle = yes,
                        "zoom" => s.zoom = v.parse::<u32>().unwrap_or(100).clamp(10, 500),
                        "file" if s.recent_files.len() < 10 && Path::new(v).is_absolute() => {
                            s.recent_files.push(v.into())
                        }
                        "window" => {
                            let pos = v
                                .split(',')
                                .filter_map(|n| n.parse::<i32>().ok())
                                .collect::<Vec<_>>();
                            if pos.len() == 4
                                && pos.iter().all(|x| (-32000..=32000).contains(x))
                                && pos[2] > 240
                                && pos[3] > 160
                            {
                                s.window = Some([pos[0], pos[1], pos[2], pos[3]])
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        if !s.recent {
            s.recent_files.clear()
        }
        s
    }
    pub fn save(&self, root: &Path) -> io::Result<()> {
        let mut data=format!("theme={}\nface={}\nsize={}\nbold={}\nitalic={}\nwrap={}\nformatting={}\nstatus={}\nrestore={}\ntabs={}\nrecent={}\nzoom={}\nmaximized={}\ncase={}\ncycle={}\n",
    self.theme,self.face.replace(['\n','\r'],""),self.size,self.bold as u8,self.italic as u8,self.wrap as u8,self.formatting as u8,self.status as u8,self.restore as u8,self.tabs as u8,self.recent as u8,self.zoom,self.maximized as u8,self.match_case as u8,self.cycle as u8);
        data.push_str(if self.spelling {
            "spelling=1\n"
        } else {
            "spelling=0\n"
        });
        if let Some([x, y, w, h]) = self.window {
            data.push_str(&format!("window={x},{y},{w},{h}\n"))
        }
        if self.recent {
            for f in &self.recent_files {
                if let Some(f) = f.to_str() {
                    if !f.contains(['\n', '\r']) {
                        data.push_str("file=");
                        data.push_str(f);
                        data.push('\n')
                    }
                }
            }
        }
        let tmp = root.join(format!("settings-{}.tmp", std::process::id()));
        let mut f = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&tmp)?;
        let result = f.write_all(data.as_bytes()).and_then(|_| f.sync_all());
        drop(f);
        let res = result.and_then(|_| fs::rename(&tmp, root.join("settings.ini")));
        if res.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        res
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_roundtrip() {
        let dir = std::env::temp_dir().join(format!("folio-prefs-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut p = Prefs::default();
        p.theme = 2;
        p.restore = false;
        p.wrap = false;
        p.spelling = true;
        p.window = Some([123, 234, 1000, 800]);
        p.add_recent(&dir.join("Файл=1.txt"));
        p.save(&dir).unwrap();
        let mut q = Prefs::load(&dir);
        assert!(!q.wrap && !q.restore && q.spelling);
        assert_eq!(q.theme, 2);
        assert_eq!(q.window, p.window);
        assert_eq!(q.recent_files, p.recent_files);
        q.recent = false;
        q.save(&dir).unwrap();
        assert!(Prefs::load(&dir).recent_files.is_empty());
        fs::remove_file(dir.join("settings.ini")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
