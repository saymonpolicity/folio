# Цвета и шрифт folio

Эталон: установленный Microsoft.WindowsNotepad 11.2609.11.0 (x64); системные ресурсы WindowsAppRuntime.2 2.7.2.0 (x64). Пакет только читался; прежние пользовательские вкладки, профиль оригинала и WindowsApps не менялись. Скилл REA v42 направил анализ доступных артефактов. Движок REA не зарегистрирован, поэтому измерения сделаны локальными проверками PE/XBF, а не выданы за результаты декомпиляции REA.

## Шрифт вкладок

- В `TabsBarResourceDictionary.xbf` `ContentPresenter` ссылается на `TabViewItemHeaderFontSize` (+1352 от начала потока узлов). Размер 12 DIP подтверждает [стандартный словарь TabView Microsoft](https://github.com/microsoft/microsoft-ui-xaml/blob/main/controls/dev/TabView/TabView_themeresources.xaml#L238-L251); в словаре самого Блокнота это ссылка, а не литерал.
- Выбранная вкладка и оба её состояния мыши устанавливают `ContentPresenter.FontWeight = SemiBold` (+3555, +3891, +4227). Отдельного семейства для выбранной вкладки нет; обычная вкладка остаётся Regular.
- [В WinUI Segoe UI Variable](https://learn.microsoft.com/en-us/windows/apps/design/style/typography) XAML автоматически подбирает оптический размер. GDI этого не делает. Для 12 DIP мы выбираем системный вариант Small, Regular 400 или явно именованный Small Semibold 600. Размер в пикселях отдельно следует за DPI; лицензионный файл шрифта не поставляется.
- На этом ПК прежний запрос GDI `Segoe UI Variable Text` + 600 фактически выбирал **Bold 700**. При 125% пример `Безымянный · Untitled` имел ширину **177 px** вместо 163 px у Small Semibold. Проверяем не запрошенный, а реальный `GetTextFaceW`, `TEXTMETRIC.tmWeight` и доступность таблицы `fvar`. Системные глифы не менялись.

## Палитра

| Элемент / токен | Тёмная | Светлая | Доказательство |
|---|---:|---:|---|
| Редактор, фон | `#272727` | `#F9F9F9` | Выбор темы в установленном `Notepad.exe`, RVA 0x14B2A0–0x14B2C0, пара COLORREF |
| Редактор, текст | `#FFFFFF` | `#000000` | Та же пара COLORREF; при системной высокой контрастности оригинал получает `COLOR_WINDOWTEXT/COLOR_WINDOW` |
| Системный fallback Mica Alt | `#0A0A0A` | `#DADADA` | `SolidBackgroundFillColorBaseAlt` в WinUI |
| Активная вкладка / корень меню / строка состояния | `#733A3A3A` | `#B3FFFFFF` | `LayerOnMicaBaseAltFillColorDefaultBrush` в XBF Notepad и литерал ARGB в WinUI |
| Текст, primary / secondary | `#FFFFFFFF` / `#C5FFFFFF` | `#E4000000` / `#9E000000` | `TextFillColorPrimary/Secondary` |
| Разделители / обводка карточки | `#15FFFFFF` / `#19000000` | `#0F000000` / `#0F000000` | `DividerStrokeColorDefault` / `CardStrokeColorDefault` |
| Карточки настроек | `#0DFFFFFF` | `#B3FFFFFF` | Стиль ExpanderEx → `ExpanderHeaderBackground` → CardBackgroundFillColorDefault |
| Поиск/замена, поверхность | `#282828` | `#F9F9F9` | `TeachingTipBackgroundBrush` → `SolidBackgroundFillColorTertiaryBrush` |
| Поиск/замена, тонкая внешняя обводка | `#66757575` | `#66757575` | `TeachingTipBorderBrush` → `SurfaceStrokeColorDefaultBrush` |
| Обычные контекстные flyout, твёрдый fallback WinUI | `#2C2C2C` | `#F9F9F9` | `AcrylicInAppFillColorDefaultBrush`, FallbackColor; отдельный от поиска |

В восьмизначных значениях первый байт — непрозрачность (ARGB), а не часть RGB. Заголовок меняется в зависимости от обоев и состояния окна; постоянного RGB для окна с Mica нет. Штатный `Notepad.exe` вызывает `DwmSetWindowAttribute(hwnd,38,...)` в RVA 0x9C5C3. Аргумент вычисляется как `2+2*(u8(flag)^1)`: вызов 0x92446 сбрасывает flag, значит выбирает 4, [`DWMSBT_TABBEDWINDOW` / Mica Alt](https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/ne-dwmapi-dwm_systembackdrop_type); есть также путь с переменным flag. `DwmExtendFrameIntoClientArea` (RVA 0x941C5) передаёт вычисляемые верхнюю и нижнюю границы, а не заливает центральный редактор.

Прозрачный холст рисуется полосами. Для полос с Mica второй GDI-проход над белой подложкой и первый над чёрной позволяют восстановить премультиплированный ARGB. На непрозрачном пути второй проход не выполняется. Ни тайминги, ни хит-боксы, ни состояние анимаций от этого не меняются.

## Как проверяется

`tests/design_colors.rs` использует только DIB и системные шрифты: проверяет фактические семейства/вес на пяти масштабах и восстанавливаемый alpha к точным токенам WinUI, отдельно от фонового редактора. Замер скорости отрисовки синтетической полосы — не измерение FPS на дисплее. Обе проверки запускаются через `tests/design.rs` (compile as a Rust test target), который также проверяет hit test, кадры, переключение тем и поведение кнопок.

Разбор XBF: `Microsoft.UI.Xaml.Controls.pri` содержит оба Fluent XBF, смещения blob 172312 и 806560 байт. За `15 2a 80 08` идут 4 байта BGRA литерала, затем `21 0a 05` и двухбайтный индекс ключа. Обе сборки словаря сходятся для используемых токенов. `RootContainer` в MainMenuBar.xbf и `RootGrid` в StatusBar.xbf связывают именно `LayerOnMicaBaseAltFillColorDefaultBrush`, а `TabsBarResourceDictionary.xbf` переопределяет этим ключом выбранный фон для Light и Dark.

Статические контрольные SHA-256:
```text
Notepad.exe 9E72114B5CC0A587CEA8A8336F15B17FE321BD026FB96A12AA6AC4AB6F52065C
Microsoft.UI.Xaml.Controls.pri A60ACD30810B371D336D6FE860C4ABCCEBE0E858E6C5291FBFED083596F780E8
TabsBarResourceDictionary.xbf 081413EA7947EBE37FB10C76D3DB34C6EE1E8B7815ED53D8915440075CA04F2D
MainMenuBar.xbf DAB1AA23221579D453DD103B7F8D5DEFEAA5428EEA1198CEDDEA91932C3E2B06
StatusBar.xbf D8956183E114D115C74E650778BA1937FA0C75C6399D9B87FB1376BFFABD6F1D
```

Не было пиксельного сравнения с открытым личным оригиналом. Установленные токены, веса, размеры, COLORREF, альфа и профиль ОС проверяются по отдельности; GDI может отличаться от DirectWrite сглаживанием. PrintWindow не воспроизводит отрисовку обоев DWM, а общий вид карточек, живого акрила и режим повышенной контрастности не считаются доказанными в отношении 1:1.
