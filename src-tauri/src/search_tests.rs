//! Exercises the same command body, real walker and streamed events without opening a WebView.
use super::*;
use std::{fs, sync::Arc};

#[derive(Clone)]
struct Events {
    chunks: Arc<Mutex<Vec<SearchResult>>>,
    stop_at_batch: Option<&'static AtomicBool>,
}
impl SearchEvents for Events {
    fn results(&self, results: Vec<SearchResult>) {
        if !results.is_empty() {
            if let Some(cancel) = self.stop_at_batch {
                cancel.store(true, Ordering::Relaxed);
            }
        }
        self.chunks.lock().unwrap().extend(results);
    }
    fn progress(&self, _: SearchProgress) {}
}

#[test]
fn actual_filtered_search_cancel_and_retry() {
    static STOP: AtomicBool = AtomicBool::new(false);
    let dir = std::env::temp_dir().join(format!(
        "snooper-filter-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    struct Fixture(PathBuf);
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let fixture = Fixture(dir);
    for i in 0..96 {
        fs::write(fixture.0.join(format!("match-{i}.TxT")), b"abc").unwrap();
    }
    fs::write(fixture.0.join("match-long.txt"), b"abcdef").unwrap();
    fs::write(fixture.0.join("match-wrong.ext"), b"abc").unwrap();
    let root = fixture.0.to_str().unwrap().to_owned();
    let options = || {
        Some(FilterInput {
            extensions: ".TXT".into(),
            min_bytes: Some(3),
            max_bytes: Some(3),
            ..Default::default()
        })
    };
    let events = Events {
        chunks: Default::default(),
        stop_at_batch: Some(&STOP),
    };
    let interrupted = tauri::async_runtime::block_on(search_with_events(
        events.clone(),
        "match".into(),
        root.clone(),
        "files".into(),
        options(),
        &STOP,
    ))
    .unwrap();
    assert!(interrupted.cancelled);
    assert!(interrupted.matched >= 32 && interrupted.matched < 96);
    let events = Events {
        chunks: Default::default(),
        stop_at_batch: None,
    };
    let completed = tauri::async_runtime::block_on(search_with_events(
        events.clone(),
        "match".into(),
        root,
        "files".into(),
        options(),
        &STOP,
    ))
    .unwrap();
    assert!(!completed.cancelled && !completed.limit_reached);
    assert_eq!(completed.matched, 96);
    let results = events.chunks.lock().unwrap();
    assert_eq!(results.len(), 96);
    assert!(results
        .iter()
        .all(|r| r.size == 3 && r.name.ends_with(".TxT")));
}
