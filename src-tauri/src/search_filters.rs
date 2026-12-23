use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

/// Optional user-selected restrictions. Only entries that match count toward the result cap.
pub struct SearchFilters {
    extensions: Vec<String>,
    min_bytes: Option<u64>,
    max_bytes: Option<u64>,
    from: Option<i64>,
    before: Option<i64>,
}

impl SearchFilters {
    pub fn new(
        kind: &str,
        ext: &str,
        min_bytes: Option<u64>,
        max_bytes: Option<u64>,
        from: Option<i64>,
        before: Option<i64>,
    ) -> Result<Self, String> {
        if !matches!(kind, "files" | "folders" | "images") {
            return Err("Choose Files, Folders, or Images.".into());
        }
        if ext.len() > 256 {
            return Err("Extension list is too long.".into());
        }
        let mut extensions = Vec::new();
        if !ext.trim().is_empty() {
            for term in ext.split(',') {
                let term = term.trim();
                let token = term.strip_prefix('.').unwrap_or(term);
                if token.is_empty()
                    || token.len() > 24
                    || !token
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"-_+".contains(&b))
                    || extensions.len() >= 12
                {
                    return Err(
                        "Use up to 12 comma-separated final extensions, such as pdf, jpg.".into(),
                    );
                }
                extensions.push(token.to_ascii_lowercase());
            }
        }
        if kind == "folders"
            && (!extensions.is_empty() || min_bytes.is_some() || max_bytes.is_some())
        {
            return Err(
                "Extension and size filters apply to files and images, not folders.".into(),
            );
        }
        if min_bytes.zip(max_bytes).is_some_and(|(lo, hi)| lo > hi) {
            return Err("Minimum size exceeds maximum size.".into());
        }
        if from.zip(before).is_some_and(|(lo, hi)| lo >= hi) {
            return Err("Modified date range is reversed or empty.".into());
        }
        Ok(Self {
            extensions,
            min_bytes,
            max_bytes,
            from,
            before,
        })
    }

    pub fn accepts(&self, path: &Path, bytes: u64, modified: Option<i64>) -> bool {
        if !self.extensions.is_empty()
            && !path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| self.extensions.iter().any(|x| x.eq_ignore_ascii_case(e)))
        {
            return false;
        }
        if self.min_bytes.is_some_and(|lo| bytes < lo)
            || self.max_bytes.is_some_and(|hi| bytes > hi)
        {
            return false;
        }
        if self.from.is_none() && self.before.is_none() {
            return true;
        }
        modified.is_some_and(|t| {
            self.from.is_none_or(|lo| t >= lo) && self.before.is_none_or(|hi| t < hi)
        })
    }
}

// Unix seconds, rounded down on both sides of the epoch.
pub fn unix_seconds(time: SystemTime) -> Option<i64> {
    match time.duration_since(UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_secs()).ok(),
        Err(e) => {
            let d = e.duration();
            i64::try_from(d.as_secs())
                .ok()?
                .checked_neg()?
                .checked_sub(i64::from(d.subsec_nanos() != 0))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_filters_accept_missing_dates_and_extensionless_files() {
        let f = SearchFilters::new("files", "", None, None, None, None).unwrap();
        assert!(f.accepts(Path::new("NOTICE"), 0, None));
    }
    #[test]
    fn combined_ranges_and_final_extension() {
        let f =
            SearchFilters::new("files", ".PDF, jpg", Some(2), Some(4), Some(10), Some(20)).unwrap();
        for (path, size, time, ok) in [
            ("report.PDF", 2, 10, true),
            ("x.final.JpG", 4, 19, true),
            ("x.pdf.bak", 3, 15, false),
            (".pdf", 3, 15, false),
            ("x.pdf", 1, 10, false),
            ("x.pdf", 5, 10, false),
            ("x.pdf", 3, 9, false),
            ("x.pdf", 3, 20, false),
        ] {
            assert_eq!(f.accepts(Path::new(path), size, Some(time)), ok);
        }
        assert!(!f.accepts(Path::new("x.pdf"), 3, None));
    }
    #[test]
    fn rejects_invalid_ranges_and_folder_file_filters() {
        for x in ["*", "jpg,,png", "a/b", "tar.gz", ".", "a b"] {
            assert!(SearchFilters::new("files", x, None, None, None, None).is_err());
        }
        assert!(SearchFilters::new("files", "", Some(3), Some(2), None, None).is_err());
        assert!(SearchFilters::new("images", "", None, None, Some(1), Some(1)).is_err());
        assert!(SearchFilters::new("folders", "pdf", None, None, None, None).is_err());
        assert!(SearchFilters::new("folders", "", Some(0), None, None, None).is_err());
        assert!(
            SearchFilters::new("folders", "", None, None, Some(-1), None)
                .unwrap()
                .accepts(Path::new("dir"), 0, Some(0))
        );
    }
    #[test]
    fn preserves_dates_before_epoch() {
        assert_eq!(unix_seconds(UNIX_EPOCH), Some(0));
        assert_eq!(
            unix_seconds(UNIX_EPOCH - std::time::Duration::from_millis(1)),
            Some(-1)
        );
    }
}
