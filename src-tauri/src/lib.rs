mod search_policy;
mod search_filters;
use search_policy::{needs_folder_totals, result_limit_reached, RESULT_LIMIT};
use ignore::{WalkBuilder, WalkState};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    process::Command,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Mutex, OnceLock,
    },
};
use tauri::{AppHandle, Emitter};
use sysinfo::{Pid, ProcessesToUpdate, System};

static CANCEL_SEARCH: AtomicBool = AtomicBool::new(false);
static PROCESS_SYSTEM: OnceLock<Mutex<System>> = OnceLock::new();

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SearchProgress {
    scanned: u64,
    matched: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct SearchResult {
    name: String,
    path: String,
    size: u64,
    modified_unix: Option<i64>,
    is_dir: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SearchSummary {
    scanned: u64,
    matched: u64,
    cancelled: bool,
    limit_reached: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Drive {
    name: String,
    path: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProcessStats {
    memory_mb: f64,
    cpu_percent: f32,
    process_count: u32,
    memory_scope: String,
}

#[tauri::command]
fn get_process_stats() -> ProcessStats {
    let system = PROCESS_SYSTEM.get_or_init(|| Mutex::new(System::new()));
    let mut system = system.lock().unwrap();
    let pid = Pid::from_u32(std::process::id());
    system.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);

    let host = system.process(pid);
    let cpu_percent = host.map(|process| process.cpu_usage()).unwrap_or(0.0);
    let host_working_set = host.map(|process| process.memory()).unwrap_or(0);

    #[cfg(windows)]
    let (memory_bytes, process_count, memory_scope) = match process_tree_private_memory() {
        Some((bytes, count)) => (bytes, count, "Private bytes · Snooper process tree".to_string()),
        None => (host_working_set, 1, "Tauri host working set · fallback".to_string()),
    };

    #[cfg(not(windows))]
    let (memory_bytes, process_count, memory_scope) = (
        host_working_set,
        1,
        "Tauri host working set".to_string(),
    );

    ProcessStats {
        memory_mb: memory_bytes as f64 / (1024.0 * 1024.0),
        cpu_percent,
        process_count,
        memory_scope,
    }
}

// Sum Windows private bytes for this process and its descendants (including WebView2).
// The snapshot is taken only when the UI requests a resource sample, not continuously.
#[cfg(windows)]
fn process_tree_private_memory() -> Option<(u64, u32)> {
    use std::{ffi::c_void, mem::{size_of, zeroed}};

    #[repr(C)]
    struct ProcessEntry32W {
        dw_size: u32,
        cnt_usage: u32,
        th32_process_id: u32,
        th32_default_heap_id: usize,
        th32_module_id: u32,
        cnt_threads: u32,
        th32_parent_process_id: u32,
        pc_pri_class_base: i32,
        dw_flags: u32,
        sz_exe_file: [u16; 260],
    }

    #[repr(C)]
    struct ProcessMemoryCountersEx {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
        private_usage: usize,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateToolhelp32Snapshot(flags: u32, process_id: u32) -> *mut c_void;
        fn Process32FirstW(snapshot: *mut c_void, entry: *mut ProcessEntry32W) -> i32;
        fn Process32NextW(snapshot: *mut c_void, entry: *mut ProcessEntry32W) -> i32;
        fn GetCurrentProcess() -> *mut c_void;
        fn OpenProcess(access: u32, inherit: i32, process_id: u32) -> *mut c_void;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }
    #[link(name = "psapi")]
    extern "system" {
        fn GetProcessMemoryInfo(
            process: *mut c_void,
            counters: *mut ProcessMemoryCountersEx,
            size: u32,
        ) -> i32;
    }

    const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const INVALID_HANDLE_VALUE: isize = -1;

    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot.is_null() || snapshot as isize == INVALID_HANDLE_VALUE {
        return None;
    }

    let mut processes: Vec<(u32, u32)> = Vec::new();
    let mut entry: ProcessEntry32W = unsafe { zeroed() };
    entry.dw_size = size_of::<ProcessEntry32W>() as u32;
    let mut has_entry = unsafe { Process32FirstW(snapshot, &mut entry) } != 0;
    while has_entry {
        processes.push((entry.th32_process_id, entry.th32_parent_process_id));
        entry.dw_size = size_of::<ProcessEntry32W>() as u32;
        has_entry = unsafe { Process32NextW(snapshot, &mut entry) } != 0;
    }
    unsafe { CloseHandle(snapshot) };

    let current_pid = std::process::id();
    let mut app_pids = vec![current_pid];
    let mut cursor = 0;
    while cursor < app_pids.len() {
        let parent = app_pids[cursor];
        for &(child, parent_pid) in &processes {
            if parent_pid == parent && !app_pids.contains(&child) {
                app_pids.push(child);
            }
        }
        cursor += 1;
    }

    let mut total_private_bytes = 0u64;
    let mut sampled_processes = 0u32;
    for process_id in app_pids {
        let handle = if process_id == current_pid {
            unsafe { GetCurrentProcess() }
        } else {
            unsafe {
                OpenProcess(
                    PROCESS_QUERY_LIMITED_INFORMATION,
                    0,
                    process_id,
                )
            }
        };
        if handle.is_null() {
            continue;
        }

        let mut counters: ProcessMemoryCountersEx = unsafe { zeroed() };
        counters.cb = size_of::<ProcessMemoryCountersEx>() as u32;
        let succeeded = unsafe {
            GetProcessMemoryInfo(handle, &mut counters, counters.cb) != 0
        };
        if succeeded {
            total_private_bytes = total_private_bytes.saturating_add(counters.private_usage as u64);
            sampled_processes += 1;
        }
        if process_id != current_pid {
            unsafe { CloseHandle(handle) };
        }
    }

    if sampled_processes == 0 {
        None
    } else {
        Some((total_private_bytes, sampled_processes))
    }
}

#[tauri::command]
fn cancel_search() {
    CANCEL_SEARCH.store(true, Ordering::Relaxed);
}

#[tauri::command]
fn get_available_drives() -> Vec<Drive> {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetLogicalDrives() -> u32;
            fn GetDriveTypeW(root_path_name: *const u16) -> u32;
        }
        let mask = unsafe { GetLogicalDrives() };
        return (0..26)
            .filter(|index| mask & (1 << index) != 0)
            .filter_map(|index| {
                let letter = (b'A' + index as u8) as char;
                let root = format!("{letter}:\\");
                let wide: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
                // DRIVE_REMOVABLE, DRIVE_FIXED, DRIVE_CDROM, DRIVE_RAMDISK.
                let drive_type = unsafe { GetDriveTypeW(wide.as_ptr()) };
                matches!(drive_type, 2 | 3 | 5 | 6).then(|| Drive { name: root.clone(), path: root })
            })
            .collect();
    }
    #[cfg(not(windows))]
    {
        vec![Drive { name: "/".into(), path: "/".into() }]
    }
}

#[tauri::command]
fn reveal_in_explorer(path: String) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::path::Path;
        let selected = Path::new(&path);
        search_policy::local::validate(selected)?;
        let is_directory = selected.is_dir();
        let folder = if is_directory {
            selected.to_path_buf()
        } else {
            selected.parent()
                .ok_or_else(|| "The selected file has no parent folder.".to_string())?
                .to_path_buf()
        };
        let item_name = if is_directory {
            String::new()
        } else {
            selected.file_name()
                .ok_or_else(|| "Could not determine the selected file name.".to_string())?
                .to_string_lossy()
                .into_owned()
        };

        // Pass paths as base64 so spaces, quotes and non-English names are safe.
        use base64::{engine::general_purpose::STANDARD, Engine as _};
        let folder_b64 = STANDARD.encode(folder.to_string_lossy().as_bytes());
        let item_b64 = STANDARD.encode(item_name.as_bytes());
        let script = format!(r#"
$ErrorActionPreference = 'Stop'
$folder = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('{folder_b64}'))
$item = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('{item_b64}'))
try {{
  $shell = New-Object -ComObject Shell.Application
  $window = $null
  foreach ($candidate in $shell.Windows()) {{
    try {{
      if ($candidate.FullName -match '\\explorer\.exe$') {{ $window = $candidate; break }}
    }} catch {{}}
  }}
  if ($null -ne $window) {{
    $window.Navigate2($folder)
    if ($item -ne '') {{
      Start-Sleep -Milliseconds 350
      try {{ $window.Document.SelectItem($item, 1 -bor 4 -bor 8 -bor 16) }} catch {{}}
    }}
  }} else {{
    Start-Process explorer.exe -ArgumentList ('"' + $folder + '"')
  }}
}} catch {{
  Start-Process explorer.exe -ArgumentList ('"' + $folder + '"')
}}
"#);
        let encoded_script = STANDARD.encode(script.encode_utf16().flat_map(|unit| unit.to_le_bytes()).collect::<Vec<_>>());
        Command::new("powershell.exe")
            .args(["-NoProfile", "-WindowStyle", "Hidden", "-EncodedCommand", &encoded_script])
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("Could not navigate File Explorer: {error}"))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err("Reusing a File Explorer window is currently supported on Windows.".into())
    }
}

fn is_image_name(name: &str) -> bool {
    let extension = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    matches!(extension.as_str(),
        "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "tif" | "tiff" |
        "svg" | "ico" | "heic" | "heif" | "avif" | "raw" | "cr2" | "nef" | "arw" | "dng")
}

#[derive(Default, serde::Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
struct FilterInput {
    extensions: String,
    min_bytes: Option<u64>,
    max_bytes: Option<u64>,
    from: Option<i64>,
    before: Option<i64>,
}

trait SearchEvents: Clone + Send + Sync + 'static {
    fn results(&self, items: Vec<SearchResult>);
    fn progress(&self, update: SearchProgress);
}

impl SearchEvents for AppHandle {
    fn results(&self, items: Vec<SearchResult>) { let _ = self.emit("search-results", items); }
    fn progress(&self, update: SearchProgress) { let _ = self.emit("search-progress", update); }
}

#[tauri::command]
async fn search_files(
    app: AppHandle,
    query: String,
    root: String,
    search_kind: String,
    filters: Option<FilterInput>,
) -> Result<SearchSummary, String> {
    search_with_events(app, query, root, search_kind, filters, &CANCEL_SEARCH).await
}

async fn search_with_events(
    app: impl SearchEvents,
    query: String,
    root: String,
    search_kind: String,
    filters: Option<FilterInput>,
    stop: &'static AtomicBool,
) -> Result<SearchSummary, String> {
    if query.trim().is_empty() {
        return Err("Enter a file name or part of a name.".into());
    }

    let search_kind = search_kind.to_lowercase();
    let input = filters.unwrap_or_default();
    let filters = search_filters::SearchFilters::new(
        &search_kind, &input.extensions, input.min_bytes, input.max_bytes, input.from, input.before,
    )?;
    let root = PathBuf::from(root);
    #[cfg(windows)]
    search_policy::local::validate(&root)?;
    if !root.is_dir() {
        return Err("The selected search location does not exist or is not a folder.".into());
    }

    stop.store(false, Ordering::Relaxed);
    let query = query.to_lowercase();
    // Leave CPU headroom for the rest of the desktop.
    let threads = std::thread::available_parallelism()
        .map(|count| count.get().saturating_sub(1).clamp(1, 4))
        .unwrap_or(2);

    tauri::async_runtime::spawn_blocking(move || {
        let scanned = AtomicU64::new(0);
        let matched = AtomicU64::new(0);
        let batch = Mutex::new(Vec::<SearchResult>::with_capacity(32));
        // Track sizes only for matching folders, without launching extra scans.
        let matched_folders = Mutex::new(HashSet::<PathBuf>::new());
        let folder_sizes = Mutex::new(HashMap::<PathBuf, u64>::new());

        let mut builder = WalkBuilder::new(root);
        #[cfg(windows)]
        builder.filter_entry(|entry| {
            // Filter before enqueueing a child for descent. On Windows the parallel
            // walker already has directory-entry metadata from enumeration.
            entry.metadata().is_ok_and(|m| search_policy::local::plain_entry(&m))
        });
        let walker = builder
            .hidden(false)
            .ignore(false)
            .git_ignore(false)
            .git_exclude(false)
            .parents(false)
            .follow_links(false)
            .threads(threads)
            .build_parallel();

        walker.run(|| {
            let app = app.clone();
            let query = query.clone();
            let search_kind = search_kind.clone();
            let filters = &filters;
            let scanned = &scanned;
            let matched = &matched;
            let batch = &batch;
            let matched_folders = &matched_folders;
            let folder_sizes = &folder_sizes;

            Box::new(move |entry| {
                if stop.load(Ordering::Relaxed) || result_limit_reached(matched.load(Ordering::Relaxed)) {
                    return WalkState::Quit;
                }

                let entry = match entry {
                    Ok(entry) => entry,
                    Err(_) => return WalkState::Continue,
                };

                let file_type = match entry.file_type() {
                    Some(kind) => kind,
                    None => return WalkState::Continue,
                };
                let is_dir = file_type.is_dir();
                let is_file = file_type.is_file();
                if !is_dir && !is_file {
                    return WalkState::Continue;
                }

                let scan_count = scanned.fetch_add(1, Ordering::Relaxed) + 1;
                let name = entry.file_name().to_string_lossy();

                if is_file && needs_folder_totals(&search_kind) {
                    if let Ok(metadata) = entry.metadata() {
                        let file_size = metadata.len();
                        let mut current = entry.path().parent();
                        let mut sizes = folder_sizes.lock().unwrap();

                        // Walkers are parallel: a child file may be visited before its
                        // matching parent folder. Accumulate into every ancestor so the
                        // final folder total is independent of traversal order.
                        while let Some(parent) = current {
                            *sizes.entry(parent.to_path_buf()).or_insert(0) += file_size;
                            current = parent.parent();
                        }
                    }
                }
                let kind_matches = match search_kind.as_str() {
                    "folders" => is_dir,
                    "images" => is_file && is_image_name(&name),
                    _ => is_file,
                };
                if kind_matches && name.to_lowercase().contains(&query) {
                    let metadata = match entry.metadata() {
                        Ok(metadata) => metadata,
                        Err(_) => return WalkState::Continue,
                    };
                    let modified_unix = metadata.modified().ok().and_then(search_filters::unix_seconds);
                    if filters.accepts(entry.path(), metadata.len(), modified_unix) {
                        let count = matched.fetch_add(1, Ordering::Relaxed) + 1;
                        if count <= RESULT_LIMIT {
                            if is_dir {
                                matched_folders.lock().unwrap().insert(entry.path().to_path_buf());
                            }
                            let result = SearchResult {
                                name: name.into_owned(),
                                path: entry.path().to_string_lossy().into_owned(),
                                size: metadata.len(),
                                modified_unix,
                                is_dir,
                            };
                            let mut pending = batch.lock().unwrap();
                            pending.push(result);
                            if pending.len() >= 32 {
                                let ready = std::mem::take(&mut *pending);
                                drop(pending);
                                app.results(ready);
                            }
                        }
                    }
                }

                if scan_count % 256 == 0 {
                    app.progress(SearchProgress {
                        scanned: scan_count,
                        matched: matched.load(Ordering::Relaxed).min(RESULT_LIMIT),
                    });
                }
                WalkState::Continue
            })
        });

        let remaining = std::mem::take(&mut *batch.lock().unwrap());
        if !remaining.is_empty() {
            app.results(remaining);
        }

        // Send final aggregate sizes for matching folders. These values are
        // based on files visited during this same traversal.
        let final_folder_sizes = folder_sizes.lock().unwrap();
        let final_matched_folders = matched_folders.lock().unwrap();
        let folder_updates: Vec<SearchResult> = final_matched_folders.iter().map(|path| {
            SearchResult {
                name: path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
                path: path.to_string_lossy().into_owned(),
                size: *final_folder_sizes.get(path).unwrap_or(&0),
                modified_unix: None,
                is_dir: true,
            }
        }).collect();
        drop(final_matched_folders);
        drop(final_folder_sizes);
        if !folder_updates.is_empty() {
            app.results(folder_updates);
        }

        let scanned_count = scanned.load(Ordering::Relaxed);
        let matched_count = matched.load(Ordering::Relaxed).min(RESULT_LIMIT);
        let cancelled = stop.load(Ordering::Relaxed);
        app.progress(SearchProgress {
            scanned: scanned_count,
            matched: matched_count,
        });

        SearchSummary {
            scanned: scanned_count,
            matched: matched_count,
            cancelled,
            limit_reached: result_limit_reached(matched_count),
        }
    })
    .await
    .map_err(|error| format!("Search worker failed: {error}"))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            search_files,
            cancel_search,
            get_available_drives,
            reveal_in_explorer,
            get_process_stats
        ])
        .run(tauri::generate_context!())
        .expect("error while running Snooper");
}

#[cfg(test)]
mod search_tests;
