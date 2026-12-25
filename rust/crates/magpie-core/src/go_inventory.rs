//! Go package inventory used by `PARITY_MATRIX.md` and CI consistency checks.
//!
//! Walks a source tree, finds every directory holding at least one non-test
//! `.go` file, and derives its import path from the nearest `go.mod`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Serialize;

/// One Go package directory discovered under the requested source tree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GoPackage {
    /// Full Go import path derived from `go.mod` and the directory location.
    pub import_path: String,
    /// Directory path relative to the module root, using `/` separators.
    pub rel_dir: String,
    /// Every `.go` file in the directory, sorted by file name.
    pub files: Vec<String>,
    /// Number of `_test.go` files in `files`.
    pub test_files: usize,
}

fn find_module_root(start: &Path) -> io::Result<(PathBuf, String)> {
    let mut current = if start.is_file() {
        start
            .parent()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no parent"))?
            .to_path_buf()
    } else {
        start.to_path_buf()
    };
    if let Ok(canonical) = current.canonicalize() {
        current = canonical;
    }
    loop {
        let go_mod = current.join("go.mod");
        if go_mod.is_file() {
            let content = fs::read_to_string(&go_mod)?;
            let module = content
                .lines()
                .map(str::trim)
                .find_map(|line| line.strip_prefix("module "))
                .map(|value| value.trim().trim_matches('"').to_string());
            return match module {
                Some(module) if !module.is_empty() => Ok((current, module)),
                _ => Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("{} does not declare a module path", go_mod.display()),
                )),
            };
        }
        match current.parent() {
            Some(parent) => current = parent.to_path_buf(),
            None => {
                return Err(io::Error::new(
                    io::ErrorKind::NotFound,
                    format!("no go.mod found above {}", start.display()),
                ));
            }
        }
    }
}

fn should_skip_dir(name: &str) -> bool {
    name == "testdata"
        || name == "target"
        || name == "node_modules"
        || name.starts_with('.')
        || name.starts_with('_')
}

fn collect_dirs(dir: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    let mut entries: Vec<_> = fs::read_dir(dir)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());

    let mut subdirs = Vec::new();
    let mut has_go = false;
    for entry in entries {
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if should_skip_dir(&name) {
                continue;
            }
            subdirs.push(entry.path());
        } else if file_type.is_file() && entry.path().extension().is_some_and(|ext| ext == "go") {
            has_go = true;
        }
    }
    if has_go {
        out.push(dir.to_path_buf());
    }
    for subdir in subdirs {
        collect_dirs(&subdir, out)?;
    }
    Ok(())
}

fn to_slash_path(path: &Path) -> String {
    path.components()
        .map(|component| component.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// Enumerate every Go package under `root`, sorted by relative directory.
///
/// A directory qualifies when it contains at least one non-test `.go` file.
/// Directories named `testdata`, `target`, `node_modules`, or starting with
/// `.` or `_` are skipped, matching the Go tool's own package walking rules.
/// The nearest ancestor `go.mod` supplies the module path for import paths.
pub fn list_go_packages(root: &Path) -> io::Result<Vec<GoPackage>> {
    let (module_root, module) = find_module_root(root)?;
    let canonical_root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());

    let mut dirs = Vec::new();
    collect_dirs(&canonical_root, &mut dirs)?;

    let mut packages = Vec::new();
    for dir in dirs {
        let mut go_files = Vec::new();
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_file()
                && path.extension().is_some_and(|ext| ext == "go")
                && let Some(name) = path.file_name()
            {
                go_files.push(name.to_string_lossy().to_string());
            }
        }
        go_files.sort();
        let test_files = go_files
            .iter()
            .filter(|name| name.ends_with("_test.go"))
            .count();
        if go_files.len() == test_files {
            continue;
        }

        let rel_dir = dir
            .strip_prefix(&module_root)
            .map(to_slash_path)
            .unwrap_or_else(|_| to_slash_path(&dir));
        let import_path = if rel_dir.is_empty() || rel_dir == "." {
            module.clone()
        } else {
            format!("{module}/{rel_dir}")
        };
        packages.push(GoPackage {
            import_path,
            rel_dir,
            files: go_files,
            test_files,
        });
    }

    packages.sort_by(|a, b| a.rel_dir.cmp(&b.rel_dir));
    Ok(packages)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create parent");
        }
        fs::write(path, content).expect("write file");
    }

    #[test]
    fn discovers_only_directories_with_non_test_go_files() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        write(&root.join("go.mod"), "module example.com/demo\n\ngo 1.26\n");
        write(&root.join("internal/alpha/a.go"), "package alpha\n");
        write(&root.join("internal/alpha/a_test.go"), "package alpha\n");
        write(&root.join("internal/alpha/sub/b.go"), "package sub\n");
        write(
            &root.join("internal/onlytest/only_test.go"),
            "package onlytest\n",
        );
        write(&root.join("internal/testdata/x.go"), "package testdata\n");
        write(&root.join("internal/alpha/notes.txt"), "not go\n");

        let packages = list_go_packages(&root.join("internal")).expect("inventory");
        let rel: Vec<_> = packages.iter().map(|pkg| pkg.rel_dir.as_str()).collect();
        assert_eq!(rel, vec!["internal/alpha", "internal/alpha/sub"]);

        assert_eq!(packages[0].import_path, "example.com/demo/internal/alpha");
        assert_eq!(packages[0].files, vec!["a.go", "a_test.go"]);
        assert_eq!(packages[0].test_files, 1);
        assert_eq!(
            packages[1].import_path,
            "example.com/demo/internal/alpha/sub"
        );
        assert_eq!(packages[1].files, vec!["b.go"]);
        assert_eq!(packages[1].test_files, 0);
    }

    #[test]
    fn missing_module_is_an_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        write(&dir.path().join("pkg/x.go"), "package pkg\n");
        let error = list_go_packages(dir.path()).expect_err("no go.mod");
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }
}
