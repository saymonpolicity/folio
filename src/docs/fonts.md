# Шрифты folio 0.2.7

Эталон: установленный Microsoft.WindowsNotepad **11.2609.11.0 x64**, Windows 11 26300, русский интерфейс. Проверены только системные настройки по умолчанию и метаданные пакета, не запущенный личный экземпляр. Файлы шрифтов в поставку не входят.

## Эталон и реализация

| Элемент | Данные оригинала | folio |
|---|---|---|
| Обычный текст и исходный Markdown | Системный HKLM DefaultFonts: Consolas, iPointSize=110 (11 пт). В локальном Notepad.exe RVA 0x5DDA ссылается на Consolas, 0x5E09 на Regular, 0x5E55 записывает 11. | Сохранён Consolas Regular 400, 11 пт при 100% масштаба документа. Окно пересчитывает размер по DPI. Явно выбранные шрифты, начертания и размеры не сбрасываются. |
| Форматированный Markdown | Штатные точные размеры, семейства и межстрочные интервалы заголовков не подтверждены локальными ресурсами. | Как раньше: основной текст использует настройку редактора; заголовки H1–H6 масштабируются от неё (170/150/132/120/112/105%, жирный); код Consolas. Реальное форматирование проверено в RichEdit, но это не сравнение с оригиналом 1:1. |
| Вкладки | TabsBarResourceDictionary: TabViewItemHeaderFontSize → 12 DIP. Три состояния выбранной задают SemiBold. | 12 DIP, Segoe UI Variable Small 400/600. Без изменений. |
| Главная строка меню и подписи команд | WinUI DefaultButtonStyle / DefaultMenuFlyoutItemStyle → ControlContentThemeFontSize 14 DIP, Normal, системное семейство. | 14 DIP, Segoe UI Variable Text 400. Без изменений. |
| Сочетания клавиш справа в меню | OverwriteStyles: KeyboardAcceleratorTextBlock → CaptionTextBlockStyle, 12 DIP, Normal. | Исправлено с Text на Small 400 при тех же 12 DIP. |
| Заголовок страницы настроек | NotepadSettingsPage: 40 DIP SemiBold, NarrowState 28 DIP. | Существующие 40/28 DIP, Display SemiBold. |
| Названия групп настроек | BodyTextBlockStyle, 14 DIP Normal. | Исправлено с 600 на 400. |
| Названия и описания карточек | ExpanderExStyles: 14 и 12 DIP, Normal. | Как раньше 14/12 DIP; интерлиньяж зависит от GDI. |
| Выбранные значения и список / «Справка» | Базовые стили WinUI ComboBox, FlyoutItem и Button: 14 DIP. | 14 DIP также в узком режиме. Многословные значения на узком окне могут обрезаться с многоточием. Не менялась геометрия карточек и списков. |
| «Информация о приложении» и имя приложения | NotepadSettingsPage: BodyTextBlockStyle 14 DIP; отдельный Bold у заголовка, не у имени. | Исправлено на 700 у заголовка и 400 у имени, Segoe UI Variable Text. |
| Диалог сохранения | ContentDialog style: заголовок 20 DIP SemiBold, тело и кнопки 14 DIP Normal. | Явно задан вес 600 для системного семейства Text Semibold; текст и кнопки 400. |
| Строка состояния | StatusBarItem и StatusBarFormattingItem: литералы FontSize 12. | 12 DIP, Segoe UI Variable Small 400. Без изменений. |

В Settings контрольные позиции потока узлов: SettingHeader +466/+477, NarrowState +2258, BodyTextBlockStyle заголовков групп +695/+754/+875/+974, About Bold +1116, имя +1176. ExpanderExStyles: ключи в +60, заголовок 14 в +412, описание 12 в +421. В установленном WinUI Controls.pri XBF начинается с +172312; относительные позиции от потока узлов: размеры Tab +130176, Caption +119955, Body +119964. Контрольные хеши и происхождение ресурсов: [REA.md](REA.md), [colors.md](colors.md). Это сведения о стилях, а не извлечённые файлы.

Документация Microsoft: [iPointSize измеряется в десятых долях пункта](https://learn.microsoft.com/windows/win32/api/commdlg/ns-commdlg-choosefontw); [размер LOGFONT от DPI и pt](https://learn.microsoft.com/windows/win32/api/wingdi/ns-wingdi-logfontw); [системное семейство Segoe UI Variable](https://learn.microsoft.com/windows/apps/design/style/typography). Рендер XAML/DirectWrite и GDI может различаться сглаживанием и округлением субпикселей. 13 DIP заголовка настроек в рамке нет в проверенном шаблоне, поэтому он оставлен как был. Отдельный исходный профиль Microsoft Notepad не открывался; его текущие личные настройки могут отличаться от фабричных.

## Проверка

- Готовый EXE на 125%: Consolas 11 пт, 400, em 18 px, реальная ширина «Ёжик ЖФ» 70 px, шаг строки 22 px. В отдельном профиле Courier New 16 пт Bold Italic: вес 700, em 27 px, 112 px и 31 px соответственно. Оба профиля пережили перезапуск без изменения документа.
- GDI: фактическое семейство, вес и наличие таблицы переменного шрифта на 100, 125, 150, 200, 300%. Отдельно проверены тёмная и светлая темы диалога и параметры его реальных контролов на 125%.
- RichEdit: реальные атрибуты основного текста, заголовка и кода в чистом и явно настроенном режиме. Исходная строка, включая кириллицу, не меняется.

```powershell
cargo test --offline --locked
rustc --edition 2021 --test tests/design.rs -o qa/design-typography.exe
.\qa\design-typography.exe
rustc --edition 2021 tests/typography_app.rs -o qa/typography-app.exe
.\qa\typography-app.exe .\target\release\folio.exe
rustc --edition 2021 tests/save_prompt_app.rs -o qa/save-prompt-typography.exe
.\qa\save-prompt-typography.exe .\target\release\folio.exe
```
