# Architecture — Snooper 0.4.5

- Frontend: React + TypeScript in the Tauri WebView2 window.
- Desktop shell: Tauri 2.
- Search engine: Rust parallel walker with a conservative worker cap.
- Search modes: files, folders and common image extensions.
- Results/progress: batched Tauri events; frontend coalesces results and progress updates to at most 10 UI publishes per second.
- Result storage: an array plus path-to-index map, avoiding a new full result map for every incoming batch.
- Result rendering: fixed-height virtualized rows; only the visible slice plus overscan is mounted.
- Cancellation: shared atomic cancellation flag.
- Folder size: matching folder paths are tracked during the same scan; file metadata lengths accumulate into matching ancestor folders and final size updates are emitted at scan completion.
- Windows integration: drive discovery and Shell.Application navigation to reuse an Explorer window.
- Resource telemetry: every five seconds while visible. On Windows, private committed bytes are summed for the app process and its descendants. CPU remains the Tauri host process reading.

The memory ring is static SVG and uses a 512 MB reference scale only. There is no continuous meter animation, canvas, WebGL, or backdrop blur.
