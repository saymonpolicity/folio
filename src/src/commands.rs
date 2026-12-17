use crate::{
    app::App,
    popup::{self, Cmd, Row},
    storage::{Encoding, Eol},
    ui::{setting_dropdown, setting_value, Hit},
    win::*,
};
const ENCODINGS: [Encoding; 5] = [
    Encoding::Utf8,
    Encoding::Utf8Bom,
    Encoding::Utf16Le,
    Encoding::Utf16Be,
    Encoding::Ansi,
];
const EOLS: [Eol; 3] = [Eol::CrLf, Eol::Lf, Eol::Cr];
fn markdown_row(ru: bool, active: bool) -> Row {
    Row::new(
        Cmd::Markdown,
        match (ru, active) {
            (true, false) => "Включить Markdown",
            (false, false) => "Enable Markdown",
            _ => "Markdown",
        },
        "Ctrl+Shift+M",
        "",
    )
    .checked(active)
}

fn toolbar_rows(key: Hit, ru: bool, markdown: bool, style: u32) -> Vec<Row> {
    use Cmd as C;
    let r = |c, ru_label, en, k, glyph| Row::new(c, if ru { ru_label } else { en }, k, glyph);
    if !markdown && key != Hit::More {
        return vec![markdown_row(ru, false)];
    }
    let headings = || {
        [
            ("Название", "Title"),
            ("Субтитр", "Subtitle"),
            ("Заголовок", "Heading"),
            ("Подзаголовок", "Subheading"),
            ("Раздел", "Section"),
            ("Подраздел", "Subsection"),
            ("Основной текст", "Body"),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (ru, en))| r(C::Heading(i), ru, en, "", ""))
    };
    let lists = || {
        [
            r(
                C::List(0),
                "Маркированный список",
                "Bulleted list",
                "",
                "\u{e8fd}",
            ),
            r(
                C::List(1),
                "Нумерованный список",
                "Numbered list",
                "",
                "\u{e90e}",
            ),
            r(
                C::List(2),
                "Контрольный список",
                "Checklist",
                "",
                "\u{e73a}",
            ),
            r(C::List(3), "Цитата", "Quote", "", ""),
        ]
    };
    let insert = || {
        [
            r(C::Table, "Вставить таблицу", "Insert table", "", "\u{f0e2}"),
            r(
                C::Image,
                "Вставить изображение",
                "Insert image",
                "",
                "\u{eb9f}",
            ),
        ]
    };
    match key {
        Hit::Heading => headings().collect(),
        Hit::List => lists().into(),
        Hit::Table => insert().into(),
        Hit::More => {
            let mut rows = vec![markdown_row(ru, markdown), Row::line()];
            rows.extend(headings().map(|row| row.enable(markdown)));
            rows.push(Row::line());
            rows.extend(lists().map(|row| row.enable(markdown)));
            rows.push(Row::line());
            rows.extend(
                [
                    r(C::Bold, "Полужирный", "Bold", "Ctrl+B", "\u{e8dd}")
                        .checked(markdown && style & 1 != 0),
                    r(C::Italic, "Курсив", "Italic", "Ctrl+I", "\u{e8db}")
                        .checked(markdown && style & 2 != 0),
                    r(
                        C::Strike,
                        "Зачёркнутый",
                        "Strikethrough",
                        "Ctrl+Shift+X",
                        "\u{ede0}",
                    )
                    .checked(markdown && style & 4 != 0),
                    r(C::Link, "Ссылка", "Link", "Ctrl+K", "\u{e71b}"),
                ]
                .into_iter()
                .chain(insert())
                .chain([r(
                    C::Clear,
                    "Очистить форматирование",
                    "Clear formatting",
                    "Ctrl+Space",
                    "\u{e75c}",
                )])
                .map(|row| row.enable(markdown)),
            );
            rows.push(Row::line());
            rows.push(r(
                C::Settings,
                "Параметры",
                "Settings",
                "Ctrl+,",
                "\u{e713}",
            ));
            rows
        }
        _ => Vec::new(),
    }
}

impl App {
    fn toolbar_anchor(&self, key: Hit) -> Hit {
        [key, Hit::More, Hit::Heading, Hit::View]
            .into_iter()
            .find(|&hit| self.layout.rect(hit).width() > 0)
            .unwrap_or(Hit::View)
    }
    pub(crate) fn prompt_markdown(&self, key: Hit) {
        self.submenu(
            self.toolbar_anchor(key),
            vec![markdown_row(self.ru, false)],
            false,
        );
    }

    pub fn zoom(&mut self, value: u32) {
        self.prefs.zoom = value.clamp(10, 500);
        self.set_fonts();
        self.status();
        self.schedule();
        redraw(self.h)
    }
    pub fn step_tab(&mut self, dir: i32) {
        if self.pages.is_empty() {
            return;
        }
        let i = (self.active() as i32 + dir).rem_euclid(self.pages.len() as i32);
        self.switch(i as _);
    }
    fn menu_name(&self, key: Hit) -> &'static str {
        let (ru, en) = match key {
            Hit::File => ("Файл", "File"),
            Hit::Edit => ("Изменить", "Edit"),
            Hit::View => ("Просмотр", "View"),
            Hit::FindOptions => ("Параметры поиска", "Find options"),
            Hit::ThemeSetting => ("Тема приложения", "App theme"),
            Hit::OpenSetting => ("Открытие файлов", "Opening files"),
            Hit::SessionSetting => ("При запуске Блокнота", "When Notepad starts"),
            Hit::Encoding => ("Кодировка", "Encoding"),
            Hit::Eol => ("Перенос строк", "Line endings"),
            Hit::Zoom => ("Масштаб", "Zoom"),
            Hit::Tab(_) => ("Меню вкладки", "Tab menu"),
            Hit::StatusFormat
            | Hit::More
            | Hit::Heading
            | Hit::List
            | Hit::Table
            | Hit::Bold
            | Hit::Italic
            | Hit::Strike
            | Hit::Link
            | Hit::ClearFormat => ("Форматирование", "Formatting"),
            _ => ("Меню", "Menu"),
        };
        self.tr(ru, en)
    }
    fn submenu(&self, key: Hit, rows: Vec<Row>, top: bool) {
        let r = self.layout.rect(key);
        let mut p = Point {
            x: r.left,
            y: r.bottom + px(if top { 0 } else { 3 }, self.dpi),
        };
        let on_right = r.right > self.layout.width * 2 / 3;
        if on_right {
            p.x = r.right
        }
        unsafe {
            ClientToScreen(self.h, &mut p);
        }
        popup::open_at(
            self.h,
            self.menu_name(key),
            rows,
            p,
            self.dpi,
            self.dark,
            on_right,
            top.then_some(key),
        )
    }
    pub fn menu(&self, key: Hit, at: Option<Point>) {
        use Cmd as C;
        let r = |c, ru, en, k, g| Row::new(c, self.tr(ru, en), k, g);
        let sep = Row::line;
        let h = self.edit();
        let sel = selection(h);
        let selected = sel.0 != sel.1;
        let mut rows = match key {
            Hit::File => vec![
                r(C::New, "Новая вкладка", "New tab", "Ctrl+N", "\u{e8a5}"),
                r(
                    C::NewMd,
                    "Новая вкладка Markdown",
                    "New Markdown tab",
                    "Ctrl+Alt+N",
                    "\u{e8a5}",
                ),
                r(
                    C::NewWindow,
                    "Новое окно",
                    "New window",
                    "Ctrl+Shift+N",
                    "\u{e78b}",
                ),
                r(C::Open, "Открыть", "Open", "Ctrl+O", "\u{e8e5}"),
                r(
                    C::Recent,
                    "Последние файлы",
                    "Recent files",
                    "›",
                    "\u{e81c}",
                )
                .enable(self.prefs.recent),
                sep(),
                r(C::Save, "Сохранить", "Save", "Ctrl+S", "\u{e74e}"),
                r(
                    C::SaveAs,
                    "Сохранить как",
                    "Save as",
                    "Ctrl+Shift+S",
                    "\u{e792}",
                ),
                r(
                    C::SaveAll,
                    "Сохранить все",
                    "Save all",
                    "Ctrl+Alt+S",
                    "\u{e74e}",
                ),
                sep(),
                r(
                    C::PageSetup,
                    "Параметры страницы",
                    "Page setup",
                    "",
                    "\u{e7c3}",
                ),
                r(C::Print, "Печать", "Print", "Ctrl+P", "\u{e749}"),
                sep(),
                r(
                    C::CloseTab,
                    "Закрыть вкладку",
                    "Close tab",
                    "Ctrl+W",
                    "\u{e8bb}",
                ),
                r(C::CloseWindow, "Закрыть окно", "Close window", "Alt+F4", ""),
                r(C::Exit, "Выйти", "Exit", "", ""),
            ],
            Hit::Edit => vec![
                r(C::Undo, "Отменить", "Undo", "Ctrl+Z", "\u{e7a7}")
                    .enable(send(h, EM_CANUNDO, 0, 0) != 0),
                sep(),
                r(C::Cut, "Вырезать", "Cut", "Ctrl+X", "\u{e8c6}").enable(selected),
                r(C::Copy, "Копировать", "Copy", "Ctrl+C", "\u{e8c8}").enable(selected),
                r(C::Paste, "Вставить", "Paste", "Ctrl+V", "\u{e77f}")
                    .enable(unsafe { IsClipboardFormatAvailable(13) != 0 }),
                r(C::Delete, "Удалить", "Delete", "Del", "\u{e74d}").enable(selected),
                sep(),
                r(C::Find, "Найти", "Find", "Ctrl+F", "\u{e721}"),
                r(C::Next, "Найти далее", "Find next", "F3", "\u{e74b}"),
                r(
                    C::Previous,
                    "Найти ранее",
                    "Find previous",
                    "Shift+F3",
                    "\u{e74a}",
                ),
                r(C::Replace, "Заменить", "Replace", "Ctrl+H", "\u{e8ab}"),
                r(C::GoTo, "Перейти", "Go to", "Ctrl+G", "\u{e8ad}"),
                sep(),
                r(
                    C::SelectAll,
                    "Выбрать все",
                    "Select all",
                    "Ctrl+A",
                    "\u{e8b3}",
                ),
                r(C::Date, "Время и дата", "Time/Date", "F5", "\u{e823}"),
                sep(),
                r(C::Font, "Шрифт", "Font", "", "\u{e8d2}"),
            ],
            Hit::View => vec![
                r(C::ShowZoom, "Масштаб", "Zoom", "›", "\u{e71e}"),
                r(C::Status, "Строка состояния", "Status bar", "", "").checked(self.prefs.status),
                r(C::Wrap, "Перенос по словам", "Word wrap", "", "").checked(self.prefs.wrap),
                r(C::Markdown, "Markdown", "Markdown", "Ctrl+Shift+M", "")
                    .checked(crate::rich::is_formatted(h)),
            ],
            Hit::Zoom => vec![
                r(C::ZoomIn, "Увеличить", "Zoom in", "Ctrl++", "\u{e8a3}"),
                r(C::ZoomOut, "Уменьшить", "Zoom out", "Ctrl+-", "\u{e71f}"),
                r(
                    C::ZoomReset,
                    "Восстановить масштаб по умолчанию",
                    "Restore default zoom",
                    "Ctrl+0",
                    "\u{e72c}",
                ),
            ],
            Hit::FindOptions => vec![
                r(C::Case, "С учетом регистра", "Match case", "", "")
                    .checked(self.prefs.match_case),
                r(C::Cycle, "Циклический переход", "Wrap around", "", "").checked(self.prefs.cycle),
            ],
            Hit::More | Hit::Heading | Hit::List | Hit::Table => {
                toolbar_rows(key, self.ru, crate::rich::is_formatted(h), self.format_active)
            }
            Hit::Eol => EOLS
                .iter()
                .enumerate()
                .map(|(j, e)| {
                    Row::new(C::Eol(j), e.label(), "", "")
                        .checked(self.docs.tabs[self.active()].eol == *e)
                })
                .collect(),
            Hit::Encoding => ENCODINGS
                .iter()
                .enumerate()
                .map(|(j, e)| {
                    Row::new(C::Encoding(j), e.ui_label(self.ru), "", "")
                        .checked(self.docs.tabs[self.active()].encoding == *e)
                })
                .collect(),
            Hit::ThemeSetting | Hit::OpenSetting | Hit::SessionSetting => {
                let (choices, selected): (&[(u8, C, &str)], u8) = match key {
                    Hit::ThemeSetting => (
                        &[
                            (1, C::Theme(1), "\u{e706}"),
                            (2, C::Theme(2), "\u{e708}"),
                            (0, C::Theme(0), "\u{e770}"),
                        ],
                        self.prefs.theme,
                    ),
                    Hit::OpenSetting => (
                        &[
                            (1, C::OpenMode(true), "\u{e8a5}"),
                            (0, C::OpenMode(false), "\u{e78b}"),
                        ],
                        self.prefs.tabs as u8,
                    ),
                    _ => (
                        &[
                            (1, C::SessionMode(true), "\u{e81c}"),
                            (0, C::SessionMode(false), "\u{e7c3}"),
                        ],
                        self.prefs.restore as u8,
                    ),
                };
                choices
                    .iter()
                    .map(|&(value, cmd, icon)| {
                        Row::new(cmd, setting_value(key, value, self.ru), "", icon)
                            .checked(value == selected)
                    })
                    .collect()
            }
            Hit::Tab(_) => vec![
                r(C::New, "Новая вкладка", "New tab", "Ctrl+N", "\u{e710}"),
                r(
                    C::Duplicate,
                    "Дублировать вкладку",
                    "Duplicate tab",
                    "",
                    "\u{e8c8}",
                ),
                sep(),
                r(
                    C::CloseTab,
                    "Закрыть вкладку",
                    "Close tab",
                    "Ctrl+W",
                    "\u{e8bb}",
                ),
                r(
                    C::CloseOthers,
                    "Закрыть другие вкладки",
                    "Close other tabs",
                    "",
                    "",
                )
                .enable(self.pages.len() > 1),
            ],
            _ => return,
        };
        if key == Hit::File && self.opening.can_cancel() {
            rows.insert(
                4,
                r(
                    C::CancelOpen,
                    "Отменить открытие",
                    "Cancel opening",
                    "Esc",
                    "\u{e711}",
                ),
            );
        }
        if let Some(p) = at {
            popup::open(
                self.h,
                self.menu_name(key),
                rows,
                p,
                self.dpi,
                self.dark,
                false,
            )
        } else {
            let anchor = if key == Hit::More {
                self.toolbar_anchor(key)
            } else {
                key
            };
            self.submenu(anchor, rows, popup::is_heading(key))
        }
    }
    pub fn settings_toggle(&mut self) {
        self.opening.preserve_active();
        self.settings = !self.settings;
        self.keyboard = Hit::None;
        self.hot = Hit::None;
        self.pushed = Hit::None;
        self.settings_scroll = 0;
        self.searching = false;
        if self.settings {
            self.motion(2, 0);
            focus(self.h)
        }
        self.reflow();
        self.caption();
        if !self.settings {
            focus(self.edit());
            self.status()
        }
    }
    pub fn command(&mut self, cmd: Cmd) {
        use Cmd as C;
        let i = self.active();
        if i >= self.pages.len() {
            return;
        }
        let h = self.edit();
        match cmd {
            C::None => {}
            C::New => self.new_tab(false),
            C::NewMd => self.new_tab(true),
            C::NewWindow => self.fork(None),
            C::Open => self.choose(),
            C::CancelOpen => {
                self.cancel_open();
            }
            C::Recent => {
                let mut rows = self
                    .prefs
                    .recent_files
                    .iter()
                    .enumerate()
                    .map(|(i, p)| Row::new(C::OpenRecent(i), p.to_string_lossy(), "", "\u{e8a5}"))
                    .collect::<Vec<_>>();
                if rows.is_empty() {
                    rows.push(
                        Row::new(
                            C::ClearRecent,
                            self.tr("Нет последних файлов", "No recent files"),
                            "",
                            "",
                        )
                        .enable(false),
                    )
                } else {
                    rows.push(Row::line());
                    rows.push(Row::new(
                        C::ClearRecent,
                        self.tr("Очистить список", "Clear list"),
                        "",
                        "\u{e74d}",
                    ))
                }
                self.submenu(Hit::File, rows, false)
            }
            C::OpenRecent(j) => {
                if let Some(p) = self.prefs.recent_files.get(j) {
                    self.open_paths_from_ui(vec![p.clone()]);
                }
            }
            C::ClearRecent => {
                self.prefs.recent_files.clear();
                self.schedule()
            }
            C::Save => {
                self.save(i, false);
            }
            C::SaveAs => {
                self.save(i, true);
            }
            C::SaveAll => {
                for j in 0..self.pages.len() {
                    self.capture(j, false);
                    if self.docs.tabs[j].dirty && !self.save(j, false) {
                        self.switch(j);
                        break;
                    }
                }
            }
            C::PageSetup => self.printer.setup(self.h),
            C::Print => {
                if !self.snapshot(i) {
                    return;
                }
                self.printer.run(
                    self.h,
                    &self.pages[i].title,
                    &self.docs.tabs[i].text,
                    &self.prefs.face,
                    self.prefs.size,
                    self.prefs.bold,
                    self.prefs.italic,
                    self.ru,
                )
            }
            C::CloseTab => {
                if self.settings {
                    self.settings_toggle()
                } else {
                    self.close_tab(i)
                }
            }
            C::CloseWindow | C::Exit => {
                post(self.h, WM_CLOSE, 0, 0);
            }
            C::Duplicate => {
                if !self.snapshot(i) {
                    return;
                }
                let mut t = self.docs.tabs[i].clone();
                t.path = None;
                t.stamp = None;
                t.dirty = !t.text.is_empty();
                self.push(t, self.pages[i].md);
                self.switch(self.pages.len() - 1);
            }
            C::CloseOthers => {
                for j in (0..self.pages.len()).rev() {
                    if j != i {
                        let before = self.pages.len();
                        self.close_tab(j);
                        if self.pages.len() == before {
                            break;
                        }
                    }
                }
            }
            C::Undo | C::Cut | C::Copy | C::Paste | C::Delete | C::SelectAll => {
                if cmd == C::SelectAll {
                    send(h, EM_SETSEL, 0, -1);
                } else {
                    send(
                        h,
                        match cmd {
                            C::Undo => EM_UNDO,
                            C::Cut => 0x300,
                            C::Copy => 0x301,
                            C::Paste => 0x302,
                            _ => 0x303,
                        },
                        0,
                        0,
                    );
                }
                self.status();
                focus(h)
            }
            C::Find => self.open_find(false),
            C::Replace => self.open_find(true),
            C::Next => self.find_next(false),
            C::Previous => self.find_next(true),
            C::GoTo => self.goto(),
            C::Date => {
                replace(h, &local_time());
                focus(h)
            }
            C::Font => {
                if let Some((font, size, bold, italic)) = pick_font(self.h, self.font_info(false)) {
                    self.prefs.face = font;
                    self.prefs.size = size;
                    self.prefs.bold = bold;
                    self.prefs.italic = italic;
                    self.set_fonts();
                    self.reflow();
                    self.status();
                    self.schedule()
                }
            }
            C::ShowZoom => {
                let k = if self.layout.rect(Hit::Zoom).width() > 0 {
                    Hit::Zoom
                } else {
                    Hit::View
                };
                let r = self.layout.rect(k);
                let mut p = Point {
                    x: r.left,
                    y: r.bottom,
                };
                unsafe {
                    ClientToScreen(self.h, &mut p);
                }
                self.menu(Hit::Zoom, Some(p))
            }
            C::ZoomIn => self.zoom(self.prefs.zoom + 10),
            C::ZoomOut => self.zoom(self.prefs.zoom.saturating_sub(10)),
            C::ZoomReset => self.zoom(100),
            C::Status => {
                self.prefs.status = !self.prefs.status;
                self.reflow();
                self.status();
                self.schedule()
            }
            C::Wrap => self.toggle_wrap(),
            C::Formatting => self.toggle_formatting_feature(),
            C::Markdown => self.toggle_formatted(),
            C::Case => {
                self.prefs.match_case = !self.prefs.match_case;
                self.schedule()
            }
            C::Cycle => {
                self.prefs.cycle = !self.prefs.cycle;
                self.schedule()
            }
            C::Theme(theme) => {
                self.prefs.theme = theme;
                self.set_theme();
                self.reflow();
                self.schedule()
            }
            C::OpenMode(tabs) => {
                if self.prefs.tabs != tabs {
                    self.prefs.tabs = tabs;
                    redraw(self.h);
                    self.schedule();
                }
            }
            C::SessionMode(restore) => {
                if self.prefs.restore == restore {
                    return;
                }
                if !restore && !crate::dialogs::save_prompt::stop_restoring(
                    self.h,
                    self.tr(
                        "Отключить восстановление вкладок? При выходе потребуется сохранить несохранённые изменения.",
                        "Turn off tab recovery? You'll be asked to save changes when closing.",
                    ),
                    self.dark,
                    self.ru,
                ) {
                    return;
                }
                self.prefs.restore = restore;
                redraw(self.h);
                self.checkpoint(false);
            }
            C::RecentMode => {
                self.prefs.recent = !self.prefs.recent;
                if !self.prefs.recent {
                    self.prefs.recent_files.clear()
                }
                redraw(self.h);
                self.schedule()
            }
            C::Encoding(j) => {
                if let Some(&enc) = ENCODINGS.get(j) {
                    let t = &mut self.docs.tabs[i];
                    if t.encoding != enc {
                        t.encoding = enc;
                        t.dirty = true;
                        self.caption();
                        redraw(self.h);
                        self.schedule()
                    }
                }
            }
            C::Eol(j) => {
                if let Some(&eol) = EOLS.get(j) {
                    let t = &mut self.docs.tabs[i];
                    if t.eol != eol {
                        t.eol = eol;
                        t.dirty = true;
                        self.caption();
                        redraw(self.h);
                        self.schedule()
                    }
                }
            }
            C::Settings => self.settings_toggle(),
            C::Correction(j) => self.proof_replace(j),
            C::EditMenu => self.menu(Hit::Edit, None),
            C::Heading(_)
            | C::List(_)
            | C::Bold
            | C::Italic
            | C::Strike
            | C::Link
            | C::Image
            | C::Table
            | C::Clear => self.format(cmd),
        }
    }
    pub fn click(&mut self, key: Hit) {
        use Cmd as C;
        use Hit as Ht;
        match key {
            Ht::Drag | Ht::None | Ht::SettingsScroll | Ht::FindPanel => {}
            Ht::Minimize => post(self.h, WM_SYSCOMMAND, 0xf020, 0),
            Ht::Maximize => post(
                self.h,
                WM_SYSCOMMAND,
                if unsafe { IsZoomed(self.h) } != 0 {
                    0xf120
                } else {
                    0xf030
                },
                0,
            ),
            Ht::Close => post(self.h, WM_CLOSE, 0, 0),
            Ht::Icon => {
                let mut p = Point {
                    x: 0,
                    y: self.layout.title.height(),
                };
                unsafe {
                    ClientToScreen(self.h, &mut p);
                }
                native_menu(self.h, p)
            }
            Ht::Tab(j) => {
                self.switch(j);
            }
            Ht::TabClose(j) => self.close_tab(j),
            Ht::AddTab => self.new_tab(false),
            Ht::PrevTabs => self.step_tab(-1),
            Ht::NextTabs => self.step_tab(1),
            Ht::File
            | Ht::Edit
            | Ht::View
            | Ht::More
            | Ht::FindOptions
            | Ht::Heading
            | Ht::List
            | Ht::Table
            | Ht::ThemeSetting
            | Ht::OpenSetting
            | Ht::SessionSetting
            | Ht::Zoom
            | Ht::Eol
            | Ht::Encoding => self.menu(key, None),
            Ht::Settings | Ht::Back => self.settings_toggle(),
            Ht::Bold => self.command(C::Bold),
            Ht::Italic => self.command(C::Italic),
            Ht::Strike => self.command(C::Strike),
            Ht::Link => self.command(C::Link),
            Ht::ClearFormat => self.command(C::Clear),
            Ht::FindExpand => {
                self.replacing = !self.replacing;
                self.reflow();
                focus(self.find)
            }
            Ht::FindPrev => self.find_next(true),
            Ht::FindNext => self.find_next(false),
            Ht::FindClose => self.close_find(),
            Ht::Replace => self.replace_match(false),
            Ht::ReplaceAll => self.replace_match(true),
            Ht::FontSetting => self.command(C::Font),
            Ht::WrapSetting => self.command(C::Wrap),
            Ht::SpellSetting => {
                self.prefs.spelling = !self.prefs.spelling;
                self.proof_changed();
                self.reflow();
                self.schedule()
            }
            Ht::FormatSetting => self.command(C::Formatting),
            Ht::RecentSetting => self.command(C::RecentMode),
            Ht::StatusFormat => self.toggle_formatted(),
            Ht::About => {
                msg(self.h,self.tr(concat!("folio ", env!("CARGO_PKG_VERSION"), "\n\nНезависимый локальный редактор на Rust для Windows 11. Не является продуктом Microsoft.\n\nВкладки сохраняются отдельно от исходных файлов в локальном профиле."),concat!("folio ", env!("CARGO_PKG_VERSION"), "\n\nAn independent local Rust editor for Windows 11. Not a Microsoft product.\n\nDrafts are saved separately from original documents in the local profile.")),0x40);
            }
        }
    }
    pub fn step_setting(&mut self, backward: bool) {
        const ORDER: [Hit; 10] = [
            Hit::Back,
            Hit::ThemeSetting,
            Hit::FontSetting,
            Hit::WrapSetting,
            Hit::FormatSetting,
            Hit::OpenSetting,
            Hit::SessionSetting,
            Hit::RecentSetting,
            Hit::SpellSetting,
            Hit::About,
        ];
        let n = ORDER.len();
        let current = ORDER.iter().position(|&k| k == self.keyboard);
        let index = if backward {
            (current.unwrap_or(0) + n - 1) % n
        } else {
            (current.unwrap_or(n - 1) + 1) % n
        };
        self.keyboard = ORDER[index];
        self.settings_scroll =
            self.view(|v| crate::ui::reveal_setting(&self.layout, v, self.keyboard));
        self.reflow()
    }
    pub fn key(&mut self, m: &Msg) -> bool {
        let ctrl = down(0x11);
        let shift = down(0x10);
        let alt = down(0x12);
        let k = m.w;
        let find = self.searching && (m.hwnd == self.find || m.hwnd == self.sub);
        use Cmd as C;
        if k == 27 {
            if self.settings {
                self.settings_toggle();
                return true;
            }
            if self.searching {
                self.close_find();
                return true;
            }
            return !crate::events::composing(m.hwnd) && self.cancel_open();
        }
        if ctrl && k == 0xbc {
            self.command(C::Settings);
            return true;
        }
        if ctrl && matches!(k, 9 | 33 | 34) {
            self.step_tab(if k == 33 || shift { -1 } else { 1 });
            return true;
        }
        if ctrl && (49..=57).contains(&k) {
            let i = if k == 57 {
                self.pages.len() - 1
            } else {
                k - 49
            };
            self.switch(i);
            return true;
        }
        if self.settings {
            if !ctrl && !alt && k == 9 {
                self.step_setting(shift);
                return true;
            }
            if !ctrl && !alt && matches!(k, 13 | 32) && self.keyboard != Hit::None {
                let choice = setting_dropdown(self.keyboard);
                self.click(self.keyboard);
                if popup::is_open() {
                    if choice {
                        popup::focus_checked();
                    } else {
                        popup::key(0x28);
                    }
                }
                return true;
            }
            if alt && k == 37 || ctrl && k == 87 {
                self.settings_toggle();
                return true;
            }
            let d = match k {
                38 => -px(48, self.dpi),
                40 => px(48, self.dpi),
                33 => -self.layout.height / 2,
                34 => self.layout.height / 2,
                36 => -self.settings_scroll,
                35 => self.layout.settings_max_scroll,
                _ => 0,
            };
            if d != 0 {
                self.keyboard = Hit::None;
                self.settings_scroll =
                    (self.settings_scroll + d).clamp(0, self.layout.settings_max_scroll);
                self.reflow();
                return true;
            }
            if !(ctrl && matches!(k, 78 | 79 | 84)) {
                return false;
            }
        }
        if shift && k == 0x79 && !find {
            self.context(self.edit(), -1);
            return true;
        }
        if alt && !ctrl && k == 77 {
            self.menu(Hit::More, None);
            popup::key(40);
            return true;
        }
        if k == 0x79 || alt && !ctrl && matches!(k, 70 | 69 | 86) {
            self.menu(
                match k {
                    69 => Hit::Edit,
                    86 => Hit::View,
                    _ => Hit::File,
                },
                None,
            );
            popup::key(40);
            return true;
        }
        if find {
            if k == 13 {
                if m.hwnd == self.sub {
                    self.replace_match(ctrl)
                } else {
                    self.find_next(shift)
                }
                return true;
            }
            if ctrl && k == 65 {
                send(m.hwnd, EM_SETSEL, 0, -1);
                return true;
            }
            if k == 9 {
                let next = if m.hwnd == self.find && self.replacing {
                    self.sub
                } else if m.hwnd == self.sub {
                    self.find
                } else {
                    self.edit()
                };
                focus(next);
                return true;
            }
        }
        if ctrl && shift && !alt && k == 77 && !find {
            self.toggle_formatted();
            return true;
        }
        if !find
            && crate::rich::is_formatted(self.edit())
            && ((ctrl && !alt && k == 86) || (!ctrl && !alt && shift && k == 45))
        {
            crate::rich::paste(self.edit());
            return true;
        }
        if !ctrl && !alt && k == 9 && !find {
            replace(self.edit(), "\t");
            return true;
        }
        if !ctrl && !alt && k == 0x5d {
            self.context(m.hwnd, -1);
            return true;
        }
        let cmd = match (ctrl, alt, shift, k) {
            (true, true, _, 78) => C::NewMd,
            (true, true, _, 83) => C::SaveAll,
            (true, false, true, 78) => C::NewWindow,
            (true, false, false, 78 | 84) => C::New,
            (true, false, _, 79) => C::Open,
            (true, false, true, 83) => C::SaveAs,
            (true, false, false, 83) => C::Save,
            (true, false, _, 80) => C::Print,
            (true, false, _, 87 | 115) => C::CloseTab,
            (true, false, _, 70) => C::Find,
            (true, false, _, 72) => C::Replace,
            (true, false, _, 71) => C::GoTo,
            (true, false, _, 65) => C::SelectAll,
            (true, false, _, 0xbb | 107) => C::ZoomIn,
            (true, false, _, 0xbd | 109) => C::ZoomOut,
            (true, false, _, 48 | 96) => C::ZoomReset,
            (false, false, true, 0x72) => C::Previous,
            (false, false, false, 0x72) => C::Next,
            (false, false, _, 0x74) => C::Date,
            (true, false, _, 66) if !find => C::Bold,
            (true, false, _, 73) if !find => C::Italic,
            (true, false, true, 88) if !find => C::Strike,
            (true, false, _, 75) if !find => C::Link,
            (true, false, _, 32) if !find => C::Clear,
            _ => return false,
        };
        self.command(cmd);
        true
    }
    pub fn context(&mut self, sender: H, l: isize) {
        let mut pt = Point { x: x(l), y: y(l) };
        if l == -1 {
            unsafe {
                GetCaretPos(&mut pt);
                pt.y += px(20, self.dpi);
                ClientToScreen(self.edit(), &mut pt);
            }
        }
        if sender == self.edit() {
            if !self.proof_menu(pt, l == -1) {
                self.menu(Hit::Edit, Some(pt));
            }
            return;
        }
        let mut local = pt;
        unsafe {
            ScreenToClient(self.h, &mut local);
        }
        match self.layout.hit(local.x, local.y) {
            Hit::Tab(j) | Hit::TabClose(j) => {
                self.switch(j);
                self.menu(Hit::Tab(j), Some(pt))
            }
            Hit::Drag | Hit::Icon => native_menu(self.h, pt),
            _ => {}
        }
    }
}
