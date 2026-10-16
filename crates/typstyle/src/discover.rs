//! Resolves the input paths to the files to format.
//!
//! Directories are walked with [`walkdir`]. Ignore-rule handling lives in
//! [`crate::gitignore`].

mod gitignore;

use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use gitignore::IgnoreWalk;
use itertools::Itertools;
use walkdir::WalkDir;

use crate::{cli::FileSelectionArgs, fs as project_fs};

/// Resolves the input paths to the files to format.
///
/// Directories are searched recursively for `.typ` files. Entries whose name
/// starts with a dot are skipped, and the standard ignore files are consulted
/// unless the selection options opt out. Explicitly named files are always
/// kept, even when they are hidden, ignored, or use another extension.
/// Duplicates are removed, and the results are sorted if any directory was
/// expanded.
///
/// Ignore matching follows the ignore patterns of the repository; it never
/// consults Git's tracked-file index, so a tracked file matching an ignore
/// pattern is skipped during recursive discovery.
pub(crate) fn resolve_typst_files(
    input: &[PathBuf],
    selection: &FileSelectionArgs,
) -> Result<Vec<PathBuf>> {
    let mut roots = Vec::new();
    let mut files = Vec::new();
    for path in input.iter().map(project_fs::normalize_path).unique() {
        if path.is_dir() {
            roots.push(path);
        } else {
            files.push(path);
        }
    }

    let has_dir = !roots.is_empty();
    let respect = selection.should_respect_ignore_files();
    for root in &roots {
        collect_files(root, respect, &mut files)?;
    }
    if has_dir {
        files.sort_unstable();
        files.dedup();
    }
    Ok(files)
}

/// Walks one root and appends the discovered `.typ` files.
fn collect_files(root: &Path, respect: bool, files: &mut Vec<PathBuf>) -> Result<()> {
    // A symlinked root is resolved for rule lookup, so it observes the same
    // ancestor rules as its target. Reported paths keep the supplied spelling.
    let mut rules = respect
        .then(|| {
            let resolved = fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
            IgnoreWalk::new(&resolved).map(|ignore| (ignore, resolved))
        })
        .transpose()?;
    let mut walker = WalkDir::new(root).follow_links(false).into_iter();
    while let Some(entry) = walker.next() {
        let entry =
            entry.with_context(|| format!("failed to discover files under {}", root.display()))?;
        let depth = entry.depth();
        if let Some((ignore, _)) = &mut rules {
            ignore.leave(depth);
        }
        let lookup = rules
            .as_ref()
            .map(|(_, resolved)| lookup_path(root, resolved, entry.path()));
        let is_dir = entry.file_type().is_dir();
        if depth > 0 {
            if is_hidden(entry.path()) {
                if is_dir {
                    walker.skip_current_dir();
                }
                continue;
            }
            if let (Some((ignore, _)), Some(lookup)) = (rules.as_ref(), lookup.as_deref())
                && ignore.is_ignored(lookup, is_dir)
            {
                if is_dir {
                    walker.skip_current_dir();
                }
                continue;
            }
        }

        if entry.file_type().is_file() && entry.path().extension() == Some("typ".as_ref()) {
            files.push(entry.path().to_path_buf());
        }

        // `WalkDir` traverses a symlinked root at depth 0 even with
        // `follow_links(false)`, while reporting its `file_type` as a symlink.
        if (depth == 0 || is_dir)
            && let (Some((ignore, _)), Some(lookup)) = (rules.as_mut(), lookup.as_deref())
        {
            ignore.enter(lookup, depth)?;
        }
    }
    Ok(())
}

/// Returns `path` relative to the walk root, joined onto the resolved root.
///
/// [`WalkDir`] entries always stay below the root they were yielded for.
fn lookup_path(root: &Path, resolved_root: &Path, path: &Path) -> PathBuf {
    let relative = path
        .strip_prefix(root)
        .expect("walk entries stay under their root");
    resolved_root.join(relative)
}

/// Returns whether the entry name starts with a dot.
fn is_hidden(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with('.'))
}
