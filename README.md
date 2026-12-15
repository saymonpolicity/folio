<p align="center">
  <img src="docs/readme-assets/folio.png" alt="folio app icon" width="64" height="64">
</p>

<h1 align="center">folio</h1>

<p align="center">
  <strong>A small, native text editor for Windows 11.</strong><br>
  Inspired by Notepad. Written in Rust.
</p>

<p align="center">
  <a href="#getting-started">Get started</a> ·
  <a href="#editing">Editing</a> ·
  <a href="#building-from-source">Build from source</a>
</p>

Jot something down, close the window, and come back to the same tab. You don't have to name a file to keep a note.

## Getting started

On **Windows 11 x64**, extract the app ZIP and run `folio.exe`. There's no installer, and your file associations stay as they are. If you only have the source, [build it with Cargo](#building-from-source).

```powershell
.\folio.exe notes.txt draft.md
.\folio.exe --new-window "meeting notes.txt"
```

## Editing

- **Pick up where you left off.** folio restores open tabs, unsaved text, selections, and scroll positions by default. Changes to an existing file stay in your draft until you save.
- **Plain text first.** Even `.md` files open as source. Turn on editable formatting with **View → Markdown** (`Ctrl+Shift+M`). The file stays Markdown.
- **At home on Windows.** Light and dark themes use Mica Alt where available. Smooth wheel scrolling follows your Windows animation setting; hold `Ctrl` while scrolling to zoom.

Use `Ctrl+F` to find, `Ctrl+H` to replace, `Ctrl+G` to jump to a line, and `F5` to insert the date and time.

## Where drafts live

Closing the **window** keeps the session. Closing a **tab** and choosing to discard changes removes it from the session.

Session files are stored **unencrypted** in `%LOCALAPPDATA%\RustNotepad`. The old folder name keeps previous drafts accessible. Save important work to a file and keep the session folder out of bug reports.

## Building from source

Use stable Rust for `x86_64-pc-windows-gnu` with its linker. From the repository root, run:

```powershell
cargo test --locked --offline
cargo build --release --locked --offline
.\target\release\folio.exe
```

There are no third-party Rust crates. The plain-text editor uses a Win32 edit control; formatted tabs use Windows RichEdit.

## Limitations

Formatted Markdown supports up to 512 KiB of UTF-8 text. Larger documents stay in plain text. Switching between plain text and formatted Markdown resets undo history.

For implementation details, see [storage and recovery](docs/storage.md) and [scrolling](docs/scroll.md) (in Russian).

## License

folio is an independent project and is not affiliated with Microsoft. Its source code and documentation are available under the [MIT license](LICENSE).

<p align="center">
  <img src="docs/readme-assets/rust.svg" alt="Rust" width="60" height="24">
  <img src="docs/readme-assets/win32.svg" alt="Win32" width="70" height="24">
  <img src="docs/readme-assets/mica-alt.svg" alt="Mica Alt" width="79" height="24">
  <img src="docs/readme-assets/mit.svg" alt="MIT" width="54" height="24">
</p>
