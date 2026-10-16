//! Integration tests for ignore-aware file discovery: standard ignore files,
//! the opt-out switch, explicit inputs, hidden entries, and failure handling.

mod common;

use std::{path::Path, process::Command};

use common::Workspace;

/// An unformatted Typst source, so that selection is observable in every mode.
const UNFORMATTED: &str = "#let a  =  0";

/// The formatted form of [`UNFORMATTED`], so expected output is shared.
const FORMATTED: &str = "#let a = 0\n";

/// The ignore-file switches used by the selection tests.
const RESPECT_FLAG: &str = "--respect-ignore-files";
const NO_RESPECT_FLAG: &str = "--no-respect-ignore-files";

/// Runs `typstyle --check` with the given selection arguments and returns the
/// sorted, project-relative paths that were selected for formatting.
fn selected(space: &Workspace, args: &[&str]) -> Vec<String> {
    selected_in(space, space.project_path(), args)
}

/// Like [`selected`], but runs the CLI from an arbitrary directory.
///
/// Reported paths keep the platform's native separators; they are normalized
/// to `/` and sorted so that assertions can compare the same relative paths
/// everywhere.
fn selected_in(space: &Workspace, dir: &Path, args: &[&str]) -> Vec<String> {
    let mut paths = selected_ordered_in(space, dir, args);
    paths.sort();
    paths
}

/// Like [`selected_in`], but preserves discovery order.
fn selected_ordered_in(space: &Workspace, dir: &Path, args: &[&str]) -> Vec<String> {
    let out = space
        .cli()
        .current_dir(dir)
        .arg("--check")
        .args(args)
        .output()
        .unwrap();
    assert!(
        matches!(out.status.code(), Some(0 | 1)),
        "unexpected exit status {:?}: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    stdout
        .lines()
        .filter_map(|line| line.strip_prefix("Would reformat: "))
        .map(|path| path.replace('\\', "/"))
        .collect()
}

/// Returns a command that runs the CLI in the project directory with the
/// given arguments.
fn cli(space: &Workspace, args: &[&str]) -> Command {
    let mut cmd = space.cli();
    cmd.args(args);
    cmd
}

#[test]
fn test_ignore_file_respected_by_default() {
    let space = Workspace::new();
    space.write(".ignore", "ignored.typ\n");
    space.write("ignored.typ", UNFORMATTED);
    space.write("included.typ", UNFORMATTED);

    assert_eq!(selected(&space, &["."]), ["included.typ"]);
    assert_eq!(
        selected(&space, &[".", NO_RESPECT_FLAG]),
        ["ignored.typ", "included.typ"]
    );
}

#[test]
fn test_repository_marker_enables_gitignore() {
    #[derive(Clone, Copy, Debug)]
    enum Marker {
        None,
        GitDir,
        JjDir,
        JjFile,
    }

    // Only a `.git` entry or a `.jj` directory marks a repository; a plain
    // `.jj` file does not, and outside a repository Git rules do not apply.
    for (marker, ignored) in [
        (Marker::None, false),
        (Marker::GitDir, true),
        (Marker::JjDir, true),
        (Marker::JjFile, false),
    ] {
        let space = Workspace::new();
        match marker {
            Marker::None => {}
            Marker::GitDir => space.git_init(),
            Marker::JjDir => space.write(".jj/working_copy", ""),
            Marker::JjFile => space.write(".jj", "not a directory\n"),
        }
        space.write(".gitignore", "ignored.typ\n");
        space.write("ignored.typ", UNFORMATTED);
        space.write("included.typ", UNFORMATTED);

        let expected = if ignored {
            vec!["included.typ"]
        } else {
            vec!["ignored.typ", "included.typ"]
        };
        assert_eq!(selected(&space, &["."]), expected, "marker: {marker:?}");
    }
}

#[test]
fn test_git_local_excludes() {
    let space = Workspace::new();
    space.git_init();
    space.write(".git/info/exclude", "excluded.typ\n");
    space.write("excluded.typ", UNFORMATTED);
    space.write("included.typ", UNFORMATTED);

    assert_eq!(selected(&space, &["."]), ["included.typ"]);
    assert_eq!(
        selected(&space, &[".", NO_RESPECT_FLAG]),
        ["excluded.typ", "included.typ"]
    );
}

#[test]
fn test_global_gitignore_not_read() {
    let space = Workspace::new();
    space.git_init();
    space.write(
        "gitconfig-global",
        "[core]\n\texcludesFile = global-ignore\n",
    );
    space.write("global-ignore", "global.typ\n");
    space.write("global.typ", UNFORMATTED);
    space.write("included.typ", UNFORMATTED);

    let out = space
        .cli()
        .env(
            "GIT_CONFIG_GLOBAL",
            space.project_path().join("gitconfig-global"),
        )
        .arg("--check")
        .arg(".")
        .output()
        .unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("global.typ"), "stdout: {stdout}");
    assert!(stdout.contains("included.typ"), "stdout: {stdout}");
}

#[test]
fn test_bom_before_ignore_comment() {
    let space = Workspace::new();
    space.git_init();
    space.write(".gitignore", "\u{feff}# comment\\\nignored.typ\n");
    space.write("ignored.typ", UNFORMATTED);
    space.write("included.typ", UNFORMATTED);

    assert_eq!(selected(&space, &["."]), ["included.typ"]);
}

#[test]
fn test_linked_worktree_local_excludes() {
    let space = Workspace::new();
    let gitdir = space.project_path().join("store/worktrees/wt");
    space.write(".git", format!("gitdir: {}\n", gitdir.display()));
    space.write("store/worktrees/wt/commondir", "../..\n");
    space.write("store/info/exclude", "excluded.typ\n");
    space.write("excluded.typ", UNFORMATTED);
    space.write("included.typ", UNFORMATTED);

    assert_eq!(selected(&space, &["."]), ["included.typ"]);
    assert_eq!(
        selected(&space, &[".", NO_RESPECT_FLAG]),
        ["excluded.typ", "included.typ"]
    );
}

#[test]
fn test_parent_rules_from_subdirectory() {
    let space = Workspace::new();
    space.git_init();
    space.write(".gitignore", "*.typ\n!keep.typ\n");
    space.write("sub/keep.typ", UNFORMATTED);
    space.write("sub/drop.typ", UNFORMATTED);
    space.write("sub/generated/also-drop.typ", UNFORMATTED);
    space.write("sub/.gitignore", "generated/\n");

    let sub = space.project_path().join("sub");
    let from_sub = selected_in(&space, &sub, &["."]);
    assert_eq!(from_sub, ["keep.typ"]);
    let opted_out = selected_in(&space, &sub, &[".", NO_RESPECT_FLAG]);
    assert_eq!(
        opted_out,
        ["drop.typ", "generated/also-drop.typ", "keep.typ"]
    );
}

#[test]
fn test_nested_repository_discovered() {
    let space = Workspace::new();
    space.write("outside.typ", UNFORMATTED);
    space.write("repo/.git/HEAD", "ref: refs/heads/main\n");
    space.write("repo/.gitignore", "drop.typ\n");
    space.write("repo/drop.typ", UNFORMATTED);
    space.write("repo/keep.typ", UNFORMATTED);

    assert_eq!(selected(&space, &["."]), ["outside.typ", "repo/keep.typ"]);
}

#[test]
fn test_nested_repository_restores_outer_rules() {
    let space = Workspace::new();
    space.git_init();
    space.write(".gitignore", "*.typ\n");
    space.write("a.typ", UNFORMATTED);
    space.write("z.typ", UNFORMATTED);
    space.write("nested/.git/HEAD", "ref: refs/heads/main\n");
    space.write("nested/.gitignore", "drop.typ\n");
    space.write("nested/drop.typ", UNFORMATTED);
    space.write("nested/keep.typ", UNFORMATTED);

    // The outer rules are suspended inside the nested repository and apply
    // again after it, so only the nested file allowed by its own rules remains.
    assert_eq!(selected(&space, &["."]), ["nested/keep.typ"]);
}

#[test]
fn test_ignore_precedence_across_directories() {
    let space = Workspace::new();
    space.git_init();
    space.write(".ignore", "sub/a.typ\n");
    space.write("sub/.gitignore", "!a.typ\n");
    space.write("sub/a.typ", UNFORMATTED);
    space.write("sub/b.typ", UNFORMATTED);

    assert_eq!(selected(&space, &["."]), ["sub/b.typ"]);
    let sub = space.project_path().join("sub");
    assert_eq!(selected_in(&space, &sub, &["."]), ["b.typ"]);
}

#[test]
fn test_parent_ignore_outside_git() {
    let space = Workspace::new();
    space.write(".ignore", "sub/a.typ\n");
    space.write("sub/a.typ", UNFORMATTED);
    space.write("sub/b.typ", UNFORMATTED);

    assert_eq!(selected(&space, &["."]), ["sub/b.typ"]);
    let sub = space.project_path().join("sub");
    assert_eq!(selected_in(&space, &sub, &["."]), ["b.typ"]);
}

#[test]
fn test_ancestor_ignore_stops_at_repository_root() {
    let space = Workspace::new();
    space.write(".ignore", "secret.typ\n");
    space.write("repo/.git/HEAD", "ref: refs/heads/main\n");
    space.write("repo/secret.typ", UNFORMATTED);
    space.write("repo/keep.typ", UNFORMATTED);

    let repo = space.project_path().join("repo");
    assert_eq!(
        selected_in(&space, &repo, &["."]),
        ["keep.typ", "secret.typ"]
    );
}

#[test]
fn test_outer_ignore_applies_inside_discovered_nested_repository() {
    let space = Workspace::new();
    space.write(".ignore", "secret.typ\n");
    space.write("nested/.git/HEAD", "ref: refs/heads/main\n");
    space.write("nested/secret.typ", UNFORMATTED);
    space.write("nested/keep.typ", UNFORMATTED);

    // `.ignore` rules encountered during the walk keep applying inside a
    // nested repository.
    assert_eq!(selected(&space, &["."]), ["nested/keep.typ"]);

    // Ancestor lookup for an explicit root stops at that root's enclosing
    // repository, so the outer `.ignore` is not read.
    let nested = space.project_path().join("nested");
    assert_eq!(
        selected_in(&space, &nested, &["."]),
        ["keep.typ", "secret.typ"]
    );
}

#[test]
fn test_case_matching_is_sensitive() {
    let space = Workspace::new();
    space.git_init();
    space.write(".gitignore", "private.typ\n");
    space.write("PRIVATE.typ", UNFORMATTED);
    space.write("included.typ", UNFORMATTED);

    assert_eq!(selected(&space, &["."]), ["PRIVATE.typ", "included.typ"]);
}

#[test]
fn test_ignored_directory_pruning_and_nested_negation() {
    let space = Workspace::new();
    space.git_init();
    space.write(".gitignore", "generated/\n*.typ\n!keep.typ\n");
    space.write("keep.typ", UNFORMATTED);
    space.write("drop.typ", UNFORMATTED);
    // A nested rule cannot re-include entries below a pruned directory.
    space.write("generated/.gitignore", "!keep.typ\n");
    space.write("generated/keep.typ", UNFORMATTED);

    assert_eq!(selected(&space, &["."]), ["keep.typ"]);
    // An explicit root overrides the exclusion of the directory itself, but
    // patterns matching individual descendants still apply.
    assert_eq!(selected(&space, &["generated"]), ["generated/keep.typ"]);
}

#[test]
fn test_explicit_files_override_ignores() {
    let space = Workspace::new();
    space.git_init();
    space.write(".gitignore", "ignored.typ\n.hidden.typ\n");
    space.write("ignored.typ", UNFORMATTED);
    space.write(".hidden.typ", UNFORMATTED);
    space.write("note.txt", UNFORMATTED);

    let out = cli(&space, &["-i", "ignored.typ", ".hidden.typ", "note.txt"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(space.read_string("ignored.typ"), FORMATTED);
    assert_eq!(space.read_string(".hidden.typ"), FORMATTED);
    assert_eq!(space.read_string("note.txt"), FORMATTED);
}

#[test]
fn test_hidden_entries_skipped_without_respect() {
    let space = Workspace::new();
    space.write(".ignore", "!.hidden.typ\n");
    space.write(".hidden.typ", UNFORMATTED);
    space.write(".hidden/inner.typ", UNFORMATTED);
    space.write("visible.typ", UNFORMATTED);

    for args in [vec!["."], vec![".", NO_RESPECT_FLAG]] {
        assert_eq!(selected(&space, &args), ["visible.typ"], "args: {args:?}");
    }
}

#[test]
fn test_explicit_hidden_directory_root() {
    let space = Workspace::new();
    space.write(".hidden/c.typ", UNFORMATTED);
    space.write(".hidden/.d.typ", UNFORMATTED);

    // An explicit hidden root is entered, but hidden descendants stay skipped.
    assert_eq!(selected(&space, &[".hidden"]), [".hidden/c.typ"]);
}

#[test]
fn test_overlapping_inputs_and_ordering() {
    let space = Workspace::new();
    space.write("a.typ", UNFORMATTED);
    space.write("b.typ", UNFORMATTED);
    space.write("sub/c.typ", UNFORMATTED);

    // The expanded directory sorts the union, and each file appears once.
    assert_eq!(
        selected(&space, &["b.typ", "."]),
        ["a.typ", "b.typ", "sub/c.typ"]
    );

    // Explicit-only inputs keep their argument order.
    assert_eq!(
        selected_ordered_in(&space, space.project_path(), &["b.typ", "a.typ"]),
        ["b.typ", "a.typ"]
    );
}

#[test]
fn test_extension_filtering() {
    let space = Workspace::new();
    space.write("lower.typ", UNFORMATTED);
    space.write("upper.TYP", UNFORMATTED);
    space.write("note.txt", UNFORMATTED);

    // Only `.typ` files are discovered, and the extension is matched exactly.
    assert_eq!(selected(&space, &["."]), ["lower.typ"]);
    // The opt-out disables ignore-file filtering only.
    assert_eq!(selected(&space, &[".", NO_RESPECT_FLAG]), ["lower.typ"]);
}

#[test]
#[cfg(unix)]
fn test_symlinks() {
    let space = Workspace::new();
    space.write("sub/real.typ", UNFORMATTED);
    std::os::unix::fs::symlink("sub/real.typ", space.project_path().join("link.typ")).unwrap();
    std::os::unix::fs::symlink("sub", space.project_path().join("linkdir")).unwrap();

    // Links found during discovery are not followed, in either mode.
    assert_eq!(selected(&space, &["."]), ["sub/real.typ"]);
    assert_eq!(selected(&space, &[".", NO_RESPECT_FLAG]), ["sub/real.typ"]);

    // Explicitly supplied links keep their direct-file handling.
    assert_eq!(selected(&space, &["link.typ"]), ["link.typ"]);
    assert_eq!(selected(&space, &["linkdir"]), ["linkdir/real.typ"]);

    let out = cli(&space, &["-i", "link.typ"]).output().unwrap();
    assert!(out.status.success());
    assert_eq!(space.read_string("sub/real.typ"), FORMATTED);
}

#[test]
fn test_symlink_directory_root_respects_root_ignore_files() {
    let space = Workspace::new();
    space.write("real/.git/HEAD", "ref: refs/heads/main\n");
    space.write("real/.gitignore", "git-ignored.typ\n");
    space.write("real/.ignore", "dot-ignored.typ\n");
    space.write("real/git-ignored.typ", UNFORMATTED);
    space.write("real/dot-ignored.typ", UNFORMATTED);
    space.write("real/keep.typ", UNFORMATTED);

    let target = space.project_path().join("real");
    let link = space.project_path().join("linkdir");
    if !try_symlink_dir(&target, &link) {
        return;
    }

    assert_eq!(selected(&space, &["linkdir"]), ["linkdir/keep.typ"]);
    assert_eq!(
        selected(&space, &["linkdir", NO_RESPECT_FLAG]),
        [
            "linkdir/dot-ignored.typ",
            "linkdir/git-ignored.typ",
            "linkdir/keep.typ",
        ]
    );
}

#[test]
fn test_symlink_directory_root_uses_target_ancestor_rules() {
    let space = Workspace::new();
    space.write("repo/.git/HEAD", "ref: refs/heads/main\n");
    space.write("repo/.gitignore", "git-ignored.typ\n");
    space.write("repo/.ignore", "dot-ignored.typ\n");
    space.write("repo/sub/git-ignored.typ", UNFORMATTED);
    space.write("repo/sub/dot-ignored.typ", UNFORMATTED);
    space.write("repo/sub/keep.typ", UNFORMATTED);

    let target = space.project_path().join("repo/sub");
    let link = space.project_path().join("linkdir");
    if !try_symlink_dir(&target, &link) {
        return;
    }

    // Rule lookup resolves the link, so the target's ancestor rules apply.
    assert_eq!(selected(&space, &["linkdir"]), ["linkdir/keep.typ"]);
    assert_eq!(selected(&space, &["repo/sub"]), ["repo/sub/keep.typ"]);

    // An in-place run through the link cannot rewrite ignored files.
    let out = cli(&space, &["-i", "linkdir"]).output().unwrap();
    assert!(out.status.success());
    assert_eq!(space.read_string("repo/sub/git-ignored.typ"), UNFORMATTED);
    assert_eq!(space.read_string("repo/sub/dot-ignored.typ"), UNFORMATTED);
    assert_eq!(space.read_string("repo/sub/keep.typ"), FORMATTED);
}

#[test]
fn test_symlinked_gitignore_is_not_read() {
    let space = Workspace::new();
    space.git_init();
    space.write("rules", "ignored.typ\n");
    let target = space.project_path().join("rules");
    let link = space.project_path().join(".gitignore");
    if !try_symlink_file(&target, &link) {
        return;
    }
    space.write("ignored.typ", UNFORMATTED);
    space.write("keep.typ", UNFORMATTED);

    // Git does not follow a symlinked `.gitignore` in the working tree.
    assert_eq!(selected(&space, &["."]), ["ignored.typ", "keep.typ"]);
}

#[test]
fn test_symlinked_gitignore_skips_target_validation() {
    let space = Workspace::new();
    space.git_init();
    // The dangling escape is invalid only if the linked file is read at all.
    space.write("rules", "bad\\\n");
    let target = space.project_path().join("rules");
    let link = space.project_path().join(".gitignore");
    if !try_symlink_file(&target, &link) {
        return;
    }
    space.write("a.typ", UNFORMATTED);

    let out = cli(&space, &["-i", "."]).output().unwrap();
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(space.read_string("a.typ"), FORMATTED);
}

fn try_symlink_dir(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).unwrap();
        true
    }
    #[cfg(windows)]
    {
        try_symlink_windows(target, link, true)
    }
}

fn try_symlink_file(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).unwrap();
        true
    }
    #[cfg(windows)]
    {
        try_symlink_windows(target, link, false)
    }
}

#[cfg(windows)]
fn try_symlink_windows(target: &Path, link: &Path, dir: bool) -> bool {
    let result = if dir {
        std::os::windows::fs::symlink_dir(target, link)
    } else {
        std::os::windows::fs::symlink_file(target, link)
    };
    match result {
        Ok(()) => true,
        Err(err)
            if err.kind() == std::io::ErrorKind::PermissionDenied
                || err.raw_os_error() == Some(1314) =>
        {
            false
        }
        Err(err) => panic!("failed to create symbolic link: {err}"),
    }
}

#[test]
fn test_last_switch_wins() {
    let space = Workspace::new();
    space.git_init();
    space.write(".gitignore", "ignored.typ\n");
    space.write("ignored.typ", UNFORMATTED);
    space.write("included.typ", UNFORMATTED);

    // The default and opt-out outcomes are covered by
    // `test_ignore_file_respected_by_default`; the last occurrence wins in
    // either order.
    assert_eq!(
        selected(&space, &[".", RESPECT_FLAG, NO_RESPECT_FLAG]),
        ["ignored.typ", "included.typ"]
    );
    assert_eq!(
        selected(&space, &[".", NO_RESPECT_FLAG, RESPECT_FLAG]),
        ["included.typ"]
    );
}

#[test]
fn test_paths_after_double_dash() {
    let space = Workspace::new();
    space.write(NO_RESPECT_FLAG, UNFORMATTED);

    // After `--`, the switch name is a path, not an argument.
    let out = cli(&space, &["-i", "--", NO_RESPECT_FLAG])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(space.read_string(NO_RESPECT_FLAG), FORMATTED);
}

#[test]
fn test_same_selection_in_every_mode() {
    let space = Workspace::new();
    space.write(".ignore", "ignored.typ\n");
    space.write("ignored.typ", UNFORMATTED);
    space.write("included.typ", UNFORMATTED);

    let stdout_mode = cli(&space, &["."]).output().unwrap();
    assert!(stdout_mode.status.success());
    assert_eq!(String::from_utf8(stdout_mode.stdout).unwrap(), FORMATTED);

    let checked = cli(&space, &["--check", "."]).output().unwrap();
    assert_eq!(checked.status.code(), Some(1));
    let diffed = cli(&space, &["--diff", "."]).output().unwrap();
    assert_eq!(diffed.status.code(), Some(1));
    let diff = String::from_utf8(diffed.stdout).unwrap();
    assert!(diff.contains("included.typ"), "diff: {diff}");
    assert!(!diff.contains("ignored.typ"), "diff: {diff}");

    let inplace = cli(&space, &["-i", "."]).output().unwrap();
    assert!(inplace.status.success());
    assert_eq!(space.read_string("included.typ"), FORMATTED);
    assert_eq!(space.read_string("ignored.typ"), UNFORMATTED);
}

#[test]
fn test_stdin_accepts_switches_without_discovery() {
    let space = Workspace::new();
    space.write(".ignore", "*.typ\n");
    space.write("ignored.typ", UNFORMATTED);

    for args in [vec![NO_RESPECT_FLAG], vec![RESPECT_FLAG]] {
        let mut cmd = cli(&space, &args);
        let mut child = cmd
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        use std::io::Write;
        child
            .stdin
            .take()
            .unwrap()
            .write_all(UNFORMATTED.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "args: {args:?}");
        assert_eq!(String::from_utf8(out.stdout).unwrap(), FORMATTED);
    }
    assert_eq!(space.read_string("ignored.typ"), UNFORMATTED);
}

#[test]
fn test_everything_ignored_warns_and_succeeds() {
    let space = Workspace::new();
    space.git_init();
    space.write(".gitignore", "*.typ\n");
    space.write("a.typ", UNFORMATTED);

    let out = cli(&space, &["-i", "-v", "."]).output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(
        stderr.contains("No Typst files found under the given path(s)."),
        "stderr: {stderr}"
    );
    assert_eq!(space.read_string("a.typ"), UNFORMATTED);
}

#[test]
fn test_malformed_ignore_rule_fails_before_formatting() {
    let space = Workspace::new();
    // A dangling escape is rejected while validating ignore rules.
    space.write(".ignore", "a\\\n");
    space.write("a.typ", UNFORMATTED);

    let out = cli(&space, &["-i", "."]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(stderr.contains(".ignore"), "stderr: {stderr}");
    assert_eq!(space.read_string("a.typ"), UNFORMATTED);
}

#[test]
#[cfg(unix)]
fn test_traversal_failure_fails_before_formatting() {
    use std::os::unix::fs::PermissionsExt;

    let space = Workspace::new();
    space.write("a.typ", UNFORMATTED);
    let locked = space.project_path().join("locked");
    std::fs::create_dir_all(&locked).unwrap();
    space.write("locked/b.typ", UNFORMATTED);
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();

    // Readers with CAP_DAC_OVERRIDE (e.g. root) cannot trigger the failure.
    let readable = std::fs::read_dir(&locked).is_ok();
    let out = cli(&space, &["-i", "."]).output().unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();

    if readable {
        return;
    }
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(space.read_string("a.typ"), UNFORMATTED);
}
