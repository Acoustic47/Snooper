# Snooper

<p align="center">
  <strong>A fast, local-first file discovery app for Windows.</strong><br />
  Find files and folders by name, inspect folder sizes, and jump straight to results in File Explorer.
</p>

<p align="center">
  <strong>1.1.0 source candidate (unreleased)</strong> · Windows x64 · Tauri 2 · React · TypeScript · Rust
</p>

---

## Overview

Snooper helps you find files and folders across your local drives without sending your file data to a cloud service. It combines a lightweight desktop interface with a Rust-powered search engine for parallel directory traversal and streamed results.

## Features

- **Search by name** — find files, folders, and image files by their names (not file contents).
- **Choose where to search** — select an available local drive or enter a folder path.
- **Live progress** — receive streamed result batches and search progress as the scan runs.
- **Cancel whenever needed** — stop an active search.
- **Advanced filters (current source)** — optionally narrow Files and Images by comma-separated final extensions and inclusive min/max file size in KiB. All three modes support inclusive local-calendar modified dates. Blank filters leave matching unchanged; filters are not saved between app launches.
- **Sort results** — organize matches by name, size, or modification date.
- **Folder-size totals** — see the sizes of matching folders based on files observed during the current traversal.
- **Work with results** — copy paths or reveal items in Windows File Explorer.
- **Resource telemetry** — view host CPU usage and sampled Snooper process-tree memory.
- **Responsive results** — virtualized rows help keep large result lists responsive.
- **Bounded results** — a search returns up to 5,000 matches.

## Distribution

This is the **source-only Snooper 1.1.0 candidate**. No executable, installer, older release, or Git history is included. To try this version, build it using the instructions below; do not substitute a previous version's installer. Use a maintainer-provided checksum to verify any future download. A SHA-256 match verifies file identity, not publisher identity.

## Build from source

### Requirements

- Windows 10/11, x64
- Node.js and npm
- Rust with the MSVC toolchain
- Microsoft C++ Build Tools
- WebView2 Runtime
- Tauri 2 Windows bundling prerequisites for NSIS and/or MSI packaging

### Development

```powershell
npm ci
npm run tauri dev
```

### Production build

```powershell
npm ci
npm run tauri build
```

The configured NSIS and MSI bundles are generated under:

```text
src-tauri/target/release/bundle/
```

## Search behaviour and limitations (current source)

- Snooper searches **file and folder names**, not the contents of files.
- Hidden and ignored entries are included in searches.
- Search and Explorer reveal require an accessible absolute local drive path. The current source rejects parent-directory components, UNC or mapped network roots, and existing reparse points (including junctions) in the selected path. Search also skips reparse entries during traversal. This is best-effort path validation, not a security boundary against concurrent filesystem changes.
- Search results are limited to 5,000 matches.
- Folder sizes are calculated from file sizes observed beneath each matching folder during the current traversal. If a search is cancelled, reaches the result cap, or encounters inaccessible files, totals may be partial.
- Folder totals are not allocated disk space and do not include filesystem metadata or alternate data streams.

## Privacy and local-first design

Snooper is designed to perform its file discovery locally.

- The production frontend is bundled with the desktop application.
- No analytics, cloud sync, updater, crash reporting, or external API client is intentionally included.
- The Vite development server binds to `127.0.0.1:1420` and is used only during development.
- The Content Security Policy allows bundled resources and Tauri's local IPC bridge, plus loopback-only Vite HMR during development.
- Snooper does not upload, modify, or delete the files it searches, and does not run automatic cleanup.

Build-time dependency installation and release downloads require internet access; that is separate from the app's intended runtime behaviour.

For the security scope and release checklist, see [SECURITY.md](SECURITY.md).

## Resource usage information

On Windows, memory reporting attempts to sum private commit bytes for Snooper and descendant processes that can be sampled. This is **not** physical RAM usage. The process count indicates how many processes were sampled, so the total may be incomplete if Windows denies access to a child process. CPU usage is reported for the Tauri host process only.

## Build and release validation

On Windows x64 the 1.1.0 frontend production build, locked all-target Rust check, and nine native tests passed. The normal optimized desktop executable opened and returned the expected file in a real filtered filesystem search. The frontend was also checked at two viewport sizes and with reduced motion.

Unsigned NSIS and MSI candidates were generated locally and checked for product version. They are not included or published with this snapshot. A clean Windows install, launch and uninstall test remains outstanding for each installer; neither code signing nor clean-machine compatibility is claimed.

## Project details

| Item | Details |
|---|---|
| Product | Snooper |
| Source candidate | 1.1.0 (unreleased) |
| Platform | Windows x64 |
| Desktop framework | Tauri 2 |
| Frontend | React, TypeScript, Vite |
| Backend | Rust |
| License | [Apache-2.0](LICENSE) |

---

Made with care by **Acoustic**.
