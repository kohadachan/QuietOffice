# QuietOffice

A small, portable, read-only viewer for Word, Excel and PowerPoint files on Windows x64. The interface is in Japanese.

[Download the latest release](https://github.com/kohadachan/QuietOffice/releases/latest) · [日本語の使い方](docs/USAGE.ja.md)

Run `QuietOffice.exe` directly or extract `QuietOffice-v0.1.2-win-x64.zip` for the application, guides and third-party notices. No installer, Microsoft Office or additional runtime is required. The executable is unsigned. Windows SmartScreen may display a warning on first launch.

## Reading files

Drop a local file on the executable or its window, or press **Ctrl+O**. Search with **Ctrl+F**, then press **F3** or **Shift+F3** to move between matches. Hold **Ctrl** while scrolling to zoom. **F5** reads the file again.

| Format | What you can read | Selection |
| --- | --- | --- |
| Word · .docx, .doc | Continuous pages with text, basic formatting, tables and embedded pictures. Japanese vertical text, columns and wrapping are approximated. | Click a paragraph or table row, or drag across several. |
| Excel · .xlsx, .xls | Worksheets, cached values, common number formats and merged ranges. XLSX also shows embedded PNG and JPEG pictures anchored over cells and some basic annotations. | Drag over cells. Use Ctrl+Page Up or Ctrl+Page Down to change sheets. |
| PowerPoint · .pptx, .ppt | Slides, text boxes, shapes, connectors and pictures. Selected PPTX charts and SmartArt have simplified previews. | Click a text box or search to bring its text to the front. Drag across boxes for a range. |

**Ctrl+A** selects the whole document, presentation or current sheet. **Ctrl+C** copies selected text. In Word and PowerPoint, **Esc** clears selection. On slides with supported effects, **Space** starts or restarts playback and **Esc** returns to a static view.

## Fidelity and limits

- Use the originating application to verify exact appearance or important values. QuietOffice makes no edits and never recalculates formulas. A missing cached value may show the formula instead. Conditional formatting and many spreadsheet drawings are omitted.
- Page breaks, text boxes, table styles, font substitution, change tracking and floating images may differ from Office. Word list numbering is simplified to bullets. Ruby readings are omitted to keep the base text searchable. Headers, footnotes and comments are outside the main reading view.
- Slide tables use text separated by tabs. Complex paths, shadows, gradients, chart types, theme details and animation timing are approximate. Some effects and media have no preview.
- Only internal PNG and JPEG pictures are decoded. Large images are scaled. The viewer limits image attempts to 256, decoded images to 128 MiB per document and the bitmap cache to 32 MiB. Some objects may be missing, especially in older binary files.
- Encrypted files, very old formats, network paths and files larger than 512 MiB are unsupported. Internal limits can exclude smaller files. Hidden spreadsheet data may be visible or copied.

## Building

See [Development and testing](docs/DEVELOPMENT.md) and [Security](SECURITY.md). The native viewer uses Rust, Win32, Direct2D, DirectWrite and Windows Imaging Component. Related applications include [QuietMD](https://github.com/kohadachan/QuietMD) and [QuietPDF](https://github.com/kohadachan/QuietPDF).

[MIT license](LICENSE)
