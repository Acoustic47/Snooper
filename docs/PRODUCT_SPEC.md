# Snooper — Product Specification

## Product identity
- Name: Snooper
- Mascot: original gray detective dog approved by the project owner
- Platform target: Windows 10/11 x64 first
- Product type: installable desktop application
- Core promise: find files quickly without wasting system resources

## Product principles
1. Resource efficiency before feature count.
2. Responsive UI during all search activity.
3. Search results should stream progressively.
4. No cloud account, telemetry, or network dependency for local search.
5. Clear feedback for inaccessible folders and partial results.
6. Accessibility, keyboard navigation, and readable scaling.

## MVP features
- Search by full or partial file name.
- Search in a selected folder or drive.
- Live progress: files scanned, matches found, elapsed time.
- Sort results; filter by extension, size, or local-calendar modified date.
- Open file; reveal file in Explorer.
- Cancel search promptly.
- Handle access-denied folders without crashing.
- Result cap and clear indication when capped.
- Cozy Detective dark theme with reduced-motion support.
- Windows installer.

## Later features (not MVP)

- Exclude folders and patterns.
- Saved search locations.
- Recent searches (local-only).
- Optional metadata index with explicit user control.
- Duplicate finder.
- Content search (opt-in; expensive and privacy-sensitive).

## Non-goals for MVP
- Cloud sync.
- Background indexing service.
- File content indexing by default.
- AI-powered search.
- Automatic scanning of every drive at startup.

## Performance acceptance tests
Targets will be set after a baseline is collected on the owner's PC. We will record:
- Idle memory after startup and 2 minutes idle.
- Peak memory at 1k, 10k, and 100k matches.
- CPU usage at idle and during search.
- Search duration for fixed benchmark trees.
- UI responsiveness while searching.
- Stop/cancel latency.

No arbitrary “under X MB” promise until measured.
