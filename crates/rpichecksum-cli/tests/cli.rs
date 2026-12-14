//! End-to-end tests that run the built `rpichecksum` binary, covering
//! behavior that only shows up at the process boundary: exit statuses,
//! stdout/stderr separation, and closed pipes.

use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

fn rpichecksum() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_rpichecksum"));
    // Keep results independent of the developer's environment.
    command.env_remove("RPICHECKSUM_BACKEND");
    command
}

fn run(args: &[&str]) -> Output {
    rpichecksum()
        .args(args)
        .output()
        .expect("failed to run rpichecksum")
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("stdout is UTF-8")
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).expect("stderr is UTF-8")
}

/// A temporary directory removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "rpichecksum-cli-{name}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Creates `root/data` with the given files and a manifest beside it.
fn manifest_fixture(temp: &TempDir, files: &[(&str, &[u8])]) -> (PathBuf, PathBuf) {
    let root = temp.path().join("data");
    for (name, contents) in files {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }
    fs::create_dir_all(&root).unwrap();
    let manifest = temp.path().join("manifest.jsonl");
    let output = run(&[
        "manifest",
        "create",
        root.to_str().unwrap(),
        "--output",
        manifest.to_str().unwrap(),
    ]);
    assert!(
        output.status.success(),
        "create failed: {}",
        stderr(&output)
    );
    (root, manifest)
}

#[test]
fn closed_stdout_exits_quietly_instead_of_panicking() {
    let temp = TempDir::new("broken-pipe");
    let file = temp.path().join("item.txt");
    fs::write(&file, b"123456789").unwrap();
    // Far more output than a pipe buffer holds, so writes hit the closed pipe.
    let args: Vec<&str> = std::iter::once("crc32c")
        .chain(std::iter::repeat_n(file.to_str().unwrap(), 20_000))
        .collect();

    let mut child = rpichecksum()
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut first_line = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut first_line)
        .unwrap();
    // Dropping the reader closes the pipe, like `| head -1`.
    let output = child.wait_with_output().unwrap();

    assert!(first_line.starts_with("e3069283  "), "line={first_line:?}");
    assert_eq!(output.status.code(), Some(141));
    assert!(!stderr(&output).contains("panicked"), "{}", stderr(&output));
}

#[test]
fn verify_accepts_uppercase_checksums() {
    let temp = TempDir::new("uppercase");
    let (_, manifest) = manifest_fixture(&temp, &[("vector.txt", b"123456789")]);
    let contents = fs::read_to_string(&manifest).unwrap();
    fs::write(&manifest, contents.replace("e3069283", "E3069283")).unwrap();

    let output = run(&["manifest", "verify", manifest.to_str().unwrap()]);

    assert!(output.status.success(), "{}", stdout(&output));
    assert!(stdout(&output).contains("OK      vector.txt"));
}

#[cfg(unix)]
#[test]
fn verify_does_not_follow_symlinked_directories() {
    let temp = TempDir::new("symlinked-dir");
    let (root, manifest) = manifest_fixture(&temp, &[("sub/item.txt", b"stable")]);
    // An identical file outside the tree: only the traversal check can fail.
    let outside = temp.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("item.txt"), b"stable").unwrap();
    fs::remove_dir_all(root.join("sub")).unwrap();
    std::os::unix::fs::symlink(&outside, root.join("sub")).unwrap();

    let output = run(&["manifest", "verify", manifest.to_str().unwrap()]);

    assert_eq!(output.status.code(), Some(1));
    assert!(stdout(&output).contains("FAILED  sub/item.txt  parent directory is a symlink: sub"));
}

#[test]
fn verify_rejects_duplicate_entries() {
    let temp = TempDir::new("duplicates");
    let (_, manifest) = manifest_fixture(&temp, &[("item.txt", b"stable")]);
    let mut contents = fs::read_to_string(&manifest).unwrap();
    let entry = contents.lines().nth(1).unwrap().to_owned();
    contents.push_str(&entry);
    contents.push('\n');
    fs::write(&manifest, contents).unwrap();

    let output = run(&["manifest", "verify", manifest.to_str().unwrap()]);

    assert_eq!(output.status.code(), Some(2));
    assert!(stderr(&output).contains(":3: duplicate manifest path: item.txt"));
    assert!(stdout(&output).is_empty());
}

#[cfg(unix)]
#[test]
fn file_names_with_newlines_stay_on_one_line() {
    let temp = TempDir::new("newline-names");
    let (root, manifest) = manifest_fixture(&temp, &[("new\nline", b"x"), ("plain", b"y")]);

    let crc = run(&["crc32c", root.join("new\nline").to_str().unwrap()]);
    let crc_stdout = stdout(&crc);
    assert!(crc.status.success());
    assert_eq!(crc_stdout.lines().count(), 1, "{crc_stdout:?}");
    assert!(crc_stdout.starts_with('\\') && crc_stdout.contains("new\\nline"));

    let verify = run(&["manifest", "verify", manifest.to_str().unwrap()]);
    assert!(verify.status.success());
    assert_eq!(
        stdout(&verify).lines().collect::<Vec<_>>(),
        [
            "\\OK      new\\nline",
            "OK      plain",
            "summary: ok=2 failed=0 missing=0 total=2"
        ]
    );
}

#[cfg(unix)]
#[test]
fn non_utf8_arguments_are_rejected_without_panicking() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let output = rpichecksum()
        .arg("crc32c")
        .arg(OsStr::from_bytes(b"bad\xffname"))
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(2));
    assert!(stdout(&output).is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("argument 2 is not valid UTF-8"), "{stderr}");
    assert!(!stderr.contains("panicked"), "{stderr}");
}

#[test]
fn usage_errors_print_the_synopsis_on_stderr() {
    let output = run(&["no-such-command"]);

    assert_eq!(output.status.code(), Some(2));
    assert!(stdout(&output).is_empty());
    assert!(stderr(&output).starts_with("unknown command: no-such-command\n\nUsage:"));
}

#[test]
fn version_flag_prints_the_package_version() {
    let output = run(&["--version"]);

    assert!(output.status.success());
    assert_eq!(
        stdout(&output),
        format!("rpichecksum {}\n", env!("CARGO_PKG_VERSION"))
    );
}
