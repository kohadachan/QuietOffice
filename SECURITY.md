# Security

QuietOffice opens local documents in a native Windows process. It does not isolate parsers in a separate sandbox. Use a trusted source for the application and keep Windows up to date.

## File handling

- The viewer opens source files for reading. It has no save or editing commands.
- The application does not run document macros, scripts, linked programs or embedded objects. Only internal package relationships are used for images and document parts.
- The viewer uses Windows components for text and image rendering. The application includes no telemetry or automatic update client.
- Copied text goes to the Windows clipboard. Clipboard history or synchronization may retain it. Hidden content, revisions and formatting are interpreted on a best-effort basis. Do not use this viewer to validate redactions.
- Input, archive, layout and image limits reduce resource use. They cannot guarantee that every malformed file is safe or readable.

## Reporting

Use private reporting under the repository's **Security** tab when available. Please keep sensitive details out of public issues. Include the application version, Windows version and a minimal description. Use synthetic documents when sharing examples.
