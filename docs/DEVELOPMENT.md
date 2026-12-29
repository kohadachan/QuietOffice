# Development and testing

Use a Windows x64 machine with the stable Rust MSVC toolchain, rustfmt, Clippy, the MSVC system libraries and a Windows SDK with the resource compiler. The build was tested with Rust 1.96. Run these commands from the repository root in Windows PowerShell.

## Build

The project uses a local Cargo cache. Fetch locked dependencies once on a connected machine. Subsequent build commands run offline.

```powershell
$env:CARGO_HOME = Join-Path $PWD '.cargo-home'
cargo fetch --locked
cargo fmt --check
cargo clippy --offline --locked --all-targets -- -D warnings
cargo test --offline --locked
.\build.ps1
.\tools\check-pe.ps1
```

The application is `dist\QuietOffice.exe`. The build uses the Rust toolchain's linker, links the C runtime statically and remaps project and toolchain paths. The PE check rejects dynamic Visual C++ runtime imports. Rebuild and redistribute the viewer when the linked runtime needs an update.

## GUI checks

Run `.\tools\gui.ps1` on Windows after building. Use `-Executable` to specify a different build or an extracted copy. The script requires Windows PowerShell, .NET Framework 4.x and permission to create a non-interactive window station and desktop.

The script generates synthetic documents and runs two passes on a private desktop. It checks that the non-interactive clipboard is separate and empty before starting the viewer.

1. The executable under test handles real file opens, drops, search, selection, copy, navigation, reload, damaged inputs and shutdown.
2. The Rust test binary runs the same window loop and actions. It also draws the live view to an in-memory bitmap using Direct2D and Windows Imaging Component. This checks text contrast, layering, shapes and other visual details at the window's DPI. It does not test a physical display or GPU output.

The second pass explicitly runs `tests::gui_session`, which is skipped by normal unit tests because it requires the driver. Its bitmap export is compiled only for tests. The script validates file hashes after each pass. Logs and images stay under `target\gui`.

## Portable package

Validate the file hash printed by the successful GUI run. Pass that hash to the packaging command, which uses the tested executable without rebuilding it.

```powershell
.\tools\package.ps1 -ExpectedHash <SHA256-from-the-GUI-run>
```

The script writes a ZIP and `SHA256SUMS.txt` beside the executable in `dist`. Use the same Rust toolchain for building and packaging. The archive includes the standard library notices from the toolchain's `share\doc\rust\COPYRIGHT-library.html` and the license texts from Cargo's locked Windows dependency graph. Verify the ZIP and the extracted executable before publishing.

`tools\export-public.ps1` copies only the files listed in `tools\public-files.txt` into a new directory. Keep this list in sync with source, build inputs, tests and public documentation. Check the exported tree and build from it before creating a separate public Git history.
