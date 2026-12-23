# Snooper security notes

## Review scope

This document describes the intended runtime behaviour and security boundaries of the source. It is not a penetration test, signed-binary review, formal security audit, or security certification.

## Runtime network behaviour

- The frontend is bundled with the application for production.
- The Vite development server is configured to bind to `127.0.0.1:1420`, not all network interfaces.
- The Content Security Policy permits the app's bundled resources and Tauri's local IPC bridge. The loopback Vite WebSocket is needed for development hot reload.
- The application source does not intentionally implement analytics, cloud sync, an updater, crash reporting, or external API calls.
- Tauri IPC is the local frontend/backend bridge; it is not itself a public LAN service.

## Native command boundary

The frontend can invoke the Rust commands registered by the application: search, cancel search, enumerate drives, reveal a result in Explorer, and read resource statistics. These native commands are trusted application code and are not sandboxed merely by the WebView CSP.

The configured default Tauri capability grants `core:default` only. No shell, filesystem, HTTP, updater or other plugin capability is configured. The Rust implementation itself performs filesystem traversal and launches PowerShell for Explorer navigation.

## Filesystem behaviour

- Search enumerates directory entries and reads metadata; it does not read file contents or calculate hashes.
- In the current source, search and Explorer reveal validate the specified absolute drive path from root to leaf, rejecting reparse points, inaccessible components, and remote or unknown drive types. Recursive search skips reparse entries before descent. These checks do not lock the filesystem against concurrent replacement or certify network isolation.
- Windows drive enumeration includes local removable, fixed, CD-ROM and RAM-disk drive types, and excludes mapped network drives.
- Search does not modify, upload or delete user files.
- Folder totals are based on file metadata observed during the current traversal. They can be partial if traversal is cancelled or entries cannot be read.

## PowerShell use

Explorer navigation uses a fixed PowerShell script. The selected folder and item name are Base64-encoded data decoded inside the script rather than interpolated as executable PowerShell syntax. The process is started without a visible window. This still relies on Windows PowerShell and COM automation and should be tested on supported Windows versions.

## Dependency and build validation

Lockfiles are committed so installs can be reproduced with `npm ci` and `cargo --locked`. Run these checks on Windows before creating a release:

```powershell
npm ci
npm audit
npm run build
cd src-tauri
cargo audit
cargo check --locked --target x86_64-pc-windows-msvc
cd ..
npm run tauri build
```

Review every audit finding rather than assuming a clean JavaScript audit covers Rust dependencies. On December 23, 2026, the locked package tree had no vulnerability-category matches in the npm audit or RustSec advisory database checked that day. RustSec reported three informational notices for dependencies outside the Windows build graph. These results can change; rerun the checks before distributing binaries.

## Release checklist

1. Run the commands above using the committed lockfiles.
2. Test search, cancellation, result limits, folder totals, sorting, clipboard and Explorer reveal on local fixed and removable drives.
3. Verify local roots work and UNC paths, mapped network locations and directory junctions are rejected.
4. Test with Wi-Fi/Ethernet disconnected after installation; distinguish Snooper behaviour from Windows, WebView2 and other installed software.
5. Inspect listening sockets and outbound connections while idle and during local search.
6. Test NSIS and MSI installers on a clean Windows account or second machine.
7. Sign the installer and executable with a code-signing certificate and publish SHA-256 hashes.
8. Keep the repository private until the maintainer explicitly approves public source publication.

Unsigned binaries may trigger Windows SmartScreen warnings and do not establish publisher identity. No claim is made that all third-party dependencies are vulnerability-free until the lockfiles have been audited.

## Reporting concerns

Avoid posting credentials, private paths, file names or sensitive security details in public issues. If no private reporting channel is available, ask the maintainer for a private channel without including those details.
