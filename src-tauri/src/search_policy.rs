//! Small policies shared by the search and Explorer commands.

pub const RESULT_LIMIT: u64 = 5_000;

pub fn result_limit_reached(count: u64) -> bool {
    count >= RESULT_LIMIT
}

pub fn needs_folder_totals(search_kind: &str) -> bool {
    search_kind == "folders"
}

#[cfg(windows)]
pub mod local {
    use std::{
        fs::{self, Metadata},
        os::windows::fs::MetadataExt,
        path::{Component, Path, Prefix},
    };

    const REPARSE_POINT: u32 = 0x400;

    pub fn plain_entry(metadata: &Metadata) -> bool {
        metadata.file_attributes() & REPARSE_POINT == 0
    }

    fn validate_with(
        path: &Path,
        local_drive: impl FnOnce(u8) -> bool,
        mut check_component: impl FnMut(&Path) -> Result<(), String>,
    ) -> Result<(), String> {
        let mut components = path.components();
        let invalid = || {
            "Choose an absolute local drive path without parent-directory components.".to_owned()
        };
        let drive = match components.next() {
            Some(Component::Prefix(prefix)) => match prefix.kind() {
                Prefix::Disk(d) | Prefix::VerbatimDisk(d) => d,
                _ => return Err(invalid()),
            },
            _ => return Err(invalid()),
        };
        if components.next() != Some(Component::RootDir)
            || !components.all(|c| matches!(c, Component::Normal(name) if !name.to_string_lossy().ends_with([' ', '.']) && !name.to_string_lossy().contains([':', '\0'])))
        {
            return Err(invalid());
        }
        // Reject remote or unknown drive types before looking at their contents.
        if !local_drive(drive) {
            return Err("Choose a local drive; unknown and network locations are disabled.".into());
        }
        // From volume root to leaf: do not query a child of a rejected component.
        let ancestors: Vec<_> = path.ancestors().collect();
        for component in ancestors.into_iter().rev() {
            check_component(component)?;
        }
        Ok(())
    }

    pub fn validate(path: &Path) -> Result<(), String> {
        validate_with(
            path,
            |drive| {
                #[link(name = "kernel32")]
                extern "system" {
                    fn GetDriveTypeW(root_path_name: *const u16) -> u32;
                }
                let root = [drive as u16, b':' as u16, b'\\' as u16, 0];
                // SAFETY: root is a live, NUL-terminated UTF-16 drive root.
                matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 5 | 6)
            },
            |component| match fs::symlink_metadata(component) {
                Ok(m) if plain_entry(&m) => Ok(()),
                Ok(_) => Err(
                    "Links, junctions and other reparse-point paths are not searched or opened."
                        .into(),
                ),
                Err(_) => Err(
                    "Cannot inspect the selected location. Choose an accessible local path.".into(),
                ),
            },
        )
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::path::PathBuf;

        #[test]
        fn invalid_syntax_and_network_drive_never_probe_children() {
            for raw in [
                r"relative",
                r"\rooted",
                r"C:relative",
                r"\\host\share\x",
                r"\\?\UNC\host\share\x",
                r"\\.\C:\x",
                r"D:\foo\..\bar",
                r"D:\ambiguous.\child",
                r"D:\a:stream",
            ] {
                assert!(
                    validate_with(
                        Path::new(raw),
                        |_| panic!("queried drive"),
                        |_| panic!("queried path")
                    )
                    .is_err(),
                    "{raw}"
                );
            }
            assert!(validate_with(
                Path::new(r"Z:\mapped"),
                |_| false,
                |_| panic!("queried remote path")
            )
            .is_err());
        }

        #[test]
        fn checks_drive_root_and_stops_at_rejected_parent() {
            for raw in [r"D:\", r"\\?\D:\"] {
                let mut seen = Vec::new();
                validate_with(
                    Path::new(raw),
                    |d| d == b'D',
                    |p| {
                        seen.push(p.to_path_buf());
                        Ok(())
                    },
                )
                .unwrap();
                assert_eq!(seen, [PathBuf::from(raw)]);
            }
            let mut seen = Vec::new();
            assert!(validate_with(
                Path::new(r"D:\good\link\child"),
                |_| true,
                |p| {
                    seen.push(p.to_path_buf());
                    if p.ends_with("link") {
                        Err("reparse".into())
                    } else {
                        Ok(())
                    }
                }
            )
            .is_err());
            assert_eq!(
                seen,
                [
                    PathBuf::from(r"D:\"),
                    PathBuf::from(r"D:\good"),
                    PathBuf::from(r"D:\good\link")
                ]
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_matches_the_walkers_stop_condition() {
        assert!(!result_limit_reached(4_999));
        assert!(result_limit_reached(5_000));
        assert!(result_limit_reached(5_001));
    }

    #[test]
    fn file_and_image_search_do_not_need_ancestor_sizes() {
        assert!(!needs_folder_totals("files"));
        assert!(!needs_folder_totals("images"));
        assert!(needs_folder_totals("folders"));
    }
}
