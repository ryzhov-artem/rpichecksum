use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashSet;
use std::env;
use std::ffi::OsString;
use std::fs::{self, File};
use std::hint::black_box;
use std::io::{self, BufRead, BufReader, BufWriter, ErrorKind, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process;
use std::time::{Duration, Instant};

use rpichecksum_core::{
    aarch64_crc_compiled, aarch64_crc_detected, aarch64_crc_runtime_available,
    aarch64_pmull_detected, backend, crc32c_with_seed, crc32c_with_seed_and_backend,
    detected_backend, environment_override, unsupported_backend_override, x86_sse42_detected,
    Crc32cBackend, BACKEND_ENV,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const BUFFER_SIZE: usize = 1024 * 1024;
const DEFAULT_BENCH_RUNS: usize = 5;
const MANIFEST_FORMAT: &str = "rpichecksum-manifest-v1";
const MANIFEST_ALGORITHM: &str = "crc32c";
/// Exit status of a process terminated by SIGPIPE (128 + 13), used when stdout
/// is closed early so pipelines observe the same result as with coreutils.
const BROKEN_PIPE_EXIT_CODE: i32 = 141;

/// Writes a line to stdout and returns early with a [`CliError`] on failure.
///
/// Rust ignores SIGPIPE, so `println!` panics when the reader of a pipe exits
/// (for example `rpichecksum crc32c * | head -1`). Propagating the error lets
/// a closed pipe end the program quietly instead.
macro_rules! outln {
    ($($arg:tt)*) => {
        writeln!(io::stdout().lock(), $($arg)*).map_err(CliError::stdout)?
    };
}

fn main() {
    let code = match run() {
        Ok(()) => 0,
        Err(error) => {
            report_error(&error);
            error.exit_code
        }
    };

    process::exit(code);
}

fn report_error(error: &CliError) {
    // Ignore write failures: there is nowhere left to report them.
    if !error.message.is_empty() {
        let _ = writeln!(io::stderr(), "{error}");
    }
    if error.show_usage {
        let _ = writeln!(io::stderr(), "\n{USAGE}");
    }
}

fn run() -> Result<(), CliError> {
    let mut args = utf8_args(env::args_os().skip(1))?.into_iter();
    let Some(command) = args.next() else {
        return Err(CliError::usage("missing command"));
    };
    let args: Vec<String> = args.collect();

    // Help and version must work even when the environment is misconfigured.
    if !matches!(
        command.as_str(),
        "-h" | "--help" | "help" | "-V" | "--version"
    ) {
        if let Some(value) = unsupported_backend_override() {
            return Err(CliError::invalid_input(format!(
                "unsupported {BACKEND_ENV} value {value:?}; \
                 expected auto, scalar, aarch64-crc, or x86-sse42"
            )));
        }
    }

    match command.as_str() {
        "info" => {
            require_no_extra_args(&args, "info")?;
            cmd_info()
        }
        "crc32c" => cmd_crc32c(&args),
        "manifest" => cmd_manifest(&args),
        "bench" => cmd_bench(&args),
        "-h" | "--help" | "help" => print_usage(),
        "-V" | "--version" => {
            require_no_extra_args(&args, &command)?;
            outln!("rpichecksum {VERSION}");
            Ok(())
        }
        other => Err(CliError::usage(format!("unknown command: {other}"))),
    }
}

fn cmd_info() -> Result<(), CliError> {
    outln!("rpichecksum {VERSION}");
    outln!("arch: {}", env::consts::ARCH);
    outln!("crc32c_backend: {}", backend());
    outln!("backend_override: {}", environment_override());
    outln!("aarch64_crc_compiled: {}", yes_no(aarch64_crc_compiled()));
    outln!("aarch64_crc: {}", yes_no(aarch64_crc_detected()));
    outln!(
        "aarch64_crc_runtime: {}",
        yes_no(aarch64_crc_runtime_available())
    );
    outln!("aarch64_pmull: {}", yes_no(aarch64_pmull_detected()));
    outln!("x86_sse42: {}", yes_no(x86_sse42_detected()));
    outln!("deb_arch: {}", deb_arch());
    outln!("note: v0.1 uses CRC hardware, not PMULL");
    Ok(())
}

fn cmd_crc32c(args: &[String]) -> Result<(), CliError> {
    let args = without_end_of_options_marker(args);
    if args.is_empty() {
        return Err(CliError::usage("crc32c requires at least one file or -"));
    }

    // Like coreutils *sum tools, report an unreadable input and continue with
    // the rest, then exit non-zero once every input has been attempted.
    let mut failed = false;
    for arg in args {
        let result = if arg == "-" {
            checksum_reader(io::stdin().lock()).map_err(|error| error.with_context("stdin"))
        } else {
            checksum_file(Path::new(arg))
        };

        match result {
            Ok(checksum) => outln!("{}", format_checksum_line(checksum, arg)),
            Err(error) => {
                failed = true;
                report_error(&error);
            }
        }
    }

    if failed {
        Err(CliError::quiet(1))
    } else {
        Ok(())
    }
}

fn cmd_manifest(args: &[String]) -> Result<(), CliError> {
    let Some(subcommand) = args.first() else {
        return Err(CliError::usage("manifest requires create or verify"));
    };

    match subcommand.as_str() {
        "create" => cmd_manifest_create(&args[1..]),
        "verify" => cmd_manifest_verify(&args[1..]),
        other => Err(CliError::usage(format!(
            "unknown manifest subcommand: {other}"
        ))),
    }
}

fn cmd_manifest_create(args: &[String]) -> Result<(), CliError> {
    if args.len() != 3 || args[1] != "--output" {
        return Err(CliError::usage(
            "usage: rpichecksum manifest create PATH --output FILE",
        ));
    }

    let root = fs::canonicalize(&args[0])
        .map_err(|source| CliError::runtime(format!("{}: {source}", args[0])))?;
    let metadata = fs::symlink_metadata(&root)
        .map_err(|source| CliError::runtime(format!("{}: {source}", root.display())))?;
    if !metadata.is_dir() {
        return Err(CliError::runtime(format!(
            "{} is not a directory",
            root.display()
        )));
    }

    let output = resolve_manifest_output_path(Path::new(&args[2]))?;
    ensure_manifest_output_outside_root(&root, &output)?;

    let mut entries = collect_manifest_entries(&root)?;
    entries.sort_by(|left, right| left.path.cmp(&right.path));
    write_manifest(&root, &entries, &output)
}

const MANIFEST_VERIFY_USAGE: &str =
    "usage: rpichecksum manifest verify FILE [--root DIR] [--strict]";

fn cmd_manifest_verify(args: &[String]) -> Result<(), CliError> {
    let verify = parse_manifest_verify_args(args)?;
    let mut manifest = read_manifest(Path::new(&verify.manifest))?;
    if let Some(root) = &verify.root {
        manifest.root = resolve_verify_root(root)?;
    }

    let mut ok = 0usize;
    let mut failed = 0usize;
    let mut missing = 0usize;

    for entry in &manifest.entries {
        match verify_manifest_entry(&manifest.root, entry) {
            VerifyResult::Ok => {
                ok += 1;
                outln!("{}", format_status_line("OK", &entry.path, None));
            }
            VerifyResult::Missing => {
                missing += 1;
                outln!("{}", format_status_line("MISSING", &entry.path, None));
            }
            VerifyResult::Failed(reason) => {
                failed += 1;
                outln!(
                    "{}",
                    format_status_line("FAILED", &entry.path, Some(&reason))
                );
            }
        }
    }

    let mut extra = 0usize;
    let mut unreadable = 0usize;
    if verify.strict {
        let found = find_extra_files(&manifest.root, &manifest.entries);
        for (path, reason) in &found.unreadable {
            unreadable += 1;
            let reason = format!("cannot check for extra files: {reason}");
            outln!("{}", format_status_line("FAILED", path, Some(&reason)));
        }
        for path in &found.extra {
            extra += 1;
            outln!("{}", format_status_line("EXTRA", path, None));
        }
    }

    if verify.strict {
        outln!(
            "summary: ok={ok} failed={failed} missing={missing} extra={extra} \
             unreadable={unreadable} total={}",
            manifest.entries.len()
        );
    } else {
        outln!(
            "summary: ok={ok} failed={failed} missing={missing} total={}",
            manifest.entries.len()
        );
    }

    // Under --strict, a path that could not be walked may hide extra files.
    if failed == 0 && missing == 0 && extra == 0 && unreadable == 0 {
        Ok(())
    } else {
        Err(CliError::quiet(1))
    }
}

fn parse_manifest_verify_args(args: &[String]) -> Result<VerifyArgs, CliError> {
    let mut manifest = None;
    let mut root = None;
    let mut strict = false;
    let mut options_ended = false;
    let mut index = 0;

    while index < args.len() {
        match args[index].as_str() {
            // After `--`, every argument is the manifest path, even "--strict".
            value if options_ended => {
                if manifest.replace(value.to_owned()).is_some() {
                    return Err(CliError::usage(MANIFEST_VERIFY_USAGE));
                }
            }
            "--" => options_ended = true,
            "--strict" => strict = true,
            "--root" => {
                index += 1;
                let Some(value) = args.get(index) else {
                    return Err(CliError::usage(
                        "manifest verify --root requires a directory",
                    ));
                };
                if root.replace(value.clone()).is_some() {
                    return Err(CliError::usage(
                        "manifest verify --root given more than once",
                    ));
                }
            }
            value if manifest.is_none() => manifest = Some(value.to_owned()),
            _ => return Err(CliError::usage(MANIFEST_VERIFY_USAGE)),
        }

        index += 1;
    }

    Ok(VerifyArgs {
        manifest: manifest.ok_or_else(|| CliError::usage(MANIFEST_VERIFY_USAGE))?,
        root,
        strict,
    })
}

/// Lists regular files under `root` that the manifest does not mention,
/// sorted by path. Symlinks are skipped, exactly as `manifest create` does.
///
/// Paths that cannot be read are collected rather than ending the walk, so
/// one unreadable directory does not hide extra files elsewhere in the tree.
fn find_extra_files(root: &Path, entries: &[ManifestEntry]) -> ExtraFiles {
    let recorded: HashSet<PathBuf> = entries
        .iter()
        .map(|entry| normalized_manifest_path(&entry.path))
        .collect();
    let relative_label = |path: &Path| match path.strip_prefix(root) {
        Ok(relative) if relative.as_os_str().is_empty() => ".".to_owned(),
        Ok(relative) => relative.to_string_lossy().into_owned(),
        Err(_) => path.to_string_lossy().into_owned(),
    };

    let mut files = Vec::new();
    let mut unreadable = Vec::new();
    // The callback never stops the walk, so the result is always Ok.
    let _ = walk_regular_files(root, &mut files, &mut |path, source| {
        // A file removed while walking is not extra; listed ones are
        // already reported MISSING by the entry checks.
        if source.kind() != ErrorKind::NotFound {
            unreadable.push((relative_label(path), source.to_string()));
        }
        Ok(())
    });

    let mut extra: Vec<String> = files
        .iter()
        .filter_map(|file| file.strip_prefix(root).ok())
        .filter(|relative| !recorded.contains(*relative))
        .map(|relative| relative.to_string_lossy().into_owned())
        .collect();
    extra.sort();
    unreadable.sort();

    ExtraFiles { extra, unreadable }
}

/// Resolves a `--root` override the same way `manifest create` resolves its
/// input, so a tree can be verified after it was moved or copied elsewhere.
fn resolve_verify_root(root: &str) -> Result<PathBuf, CliError> {
    let resolved =
        fs::canonicalize(root).map_err(|source| CliError::runtime(format!("{root}: {source}")))?;
    if !resolved.is_dir() {
        return Err(CliError::runtime(format!(
            "{} is not a directory",
            resolved.display()
        )));
    }

    Ok(resolved)
}

fn cmd_bench(args: &[String]) -> Result<(), CliError> {
    let bench = parse_bench_args(args)?;
    let buffer = deterministic_buffer(bench.size)?;
    if bench.compare {
        let auto = run_bench_case("auto", detected_backend(), &buffer, &bench);
        let scalar = run_bench_case("scalar", Crc32cBackend::Scalar, &buffer, &bench);

        print_bench_result(&auto)?;
        outln!();
        print_bench_result(&scalar)?;
        if scalar.throughput_mib_s > 0.0 {
            outln!();
            outln!(
                "speedup_auto_vs_scalar: {:.3}",
                auto.throughput_mib_s / scalar.throughput_mib_s
            );
        }
    } else {
        let result = run_bench_case("configured", backend(), &buffer, &bench);
        print_bench_result(&result)?;
    }

    Ok(())
}

fn parse_bench_args(args: &[String]) -> Result<BenchArgs, CliError> {
    let mut size = None;
    let mut iterations = None;
    let mut runs = DEFAULT_BENCH_RUNS;
    let mut compare = false;
    let mut index = 0;

    while index < args.len() {
        match args[index].as_str() {
            "--compare" => {
                compare = true;
            }
            "--size" => {
                index += 1;
                let Some(value) = args.get(index) else {
                    return Err(CliError::usage("bench --size requires a value"));
                };
                size = Some(parse_usize(value, "size")?);
            }
            "--iterations" => {
                index += 1;
                let Some(value) = args.get(index) else {
                    return Err(CliError::usage("bench --iterations requires a value"));
                };
                iterations = Some(parse_u64(value, "iterations")?);
            }
            "--runs" => {
                index += 1;
                let Some(value) = args.get(index) else {
                    return Err(CliError::usage("bench --runs requires a value"));
                };
                runs = parse_usize(value, "runs")?;
                if runs == 0 {
                    return Err(CliError::usage("runs must be at least 1"));
                }
            }
            other => return Err(CliError::usage(format!("unknown bench argument: {other}"))),
        }

        index += 1;
    }

    Ok(BenchArgs {
        size: size.ok_or_else(|| CliError::usage("bench requires --size BYTES"))?,
        iterations: iterations.ok_or_else(|| CliError::usage("bench requires --iterations N"))?,
        runs,
        compare,
    })
}

/// Times `bench.runs` independent runs of `bench.iterations` checksums and
/// reports the median, which is robust to scheduler noise and frequency
/// ramp-up, along with the fastest and slowest run.
fn run_bench_case(
    label: &'static str,
    backend: Crc32cBackend,
    buffer: &[u8],
    bench: &BenchArgs,
) -> BenchResult {
    let mut elapsed_runs = Vec::with_capacity(bench.runs);
    let mut checksum = 0;

    for _ in 0..bench.runs {
        let started = Instant::now();
        checksum = 0;
        for _ in 0..bench.iterations {
            // black_box keeps the compiler from specializing on the constant
            // buffer and backend or from hoisting work out of the loop.
            checksum =
                crc32c_with_seed_and_backend(checksum, black_box(buffer), black_box(backend));
        }
        checksum = black_box(checksum);
        elapsed_runs.push(started.elapsed());
    }

    elapsed_runs.sort_unstable();
    let median = median_duration(&elapsed_runs);
    let bytes_processed = buffer.len() as f64 * bench.iterations as f64;
    let throughput = |elapsed: Duration| {
        if elapsed.as_secs_f64() > 0.0 {
            bytes_processed / (1024.0 * 1024.0) / elapsed.as_secs_f64()
        } else {
            0.0
        }
    };

    BenchResult {
        label,
        backend,
        size: buffer.len(),
        iterations: bench.iterations,
        runs: bench.runs,
        checksum,
        elapsed_ms: median.as_secs_f64() * 1000.0,
        throughput_mib_s: throughput(median),
        throughput_mib_s_min: throughput(elapsed_runs[elapsed_runs.len() - 1]),
        throughput_mib_s_max: throughput(elapsed_runs[0]),
    }
}

/// Median of sorted, non-empty durations; the mean of the middle two when
/// the count is even.
fn median_duration(sorted: &[Duration]) -> Duration {
    let middle = sorted.len() / 2;
    if sorted.len().is_multiple_of(2) {
        (sorted[middle - 1] + sorted[middle]) / 2
    } else {
        sorted[middle]
    }
}

fn print_bench_result(result: &BenchResult) -> Result<(), CliError> {
    outln!("case: {}", result.label);
    outln!("backend: {}", result.backend);
    outln!("size: {}", result.size);
    outln!("iterations: {}", result.iterations);
    outln!("runs: {}", result.runs);
    outln!("checksum: {:08x}", result.checksum);
    outln!("elapsed_ms: {:.3}", result.elapsed_ms);
    outln!("throughput_mib_s: {:.3}", result.throughput_mib_s);
    outln!("throughput_mib_s_min: {:.3}", result.throughput_mib_s_min);
    outln!("throughput_mib_s_max: {:.3}", result.throughput_mib_s_max);
    Ok(())
}

fn deterministic_buffer(size: usize) -> Result<Vec<u8>, CliError> {
    let mut buffer = Vec::new();
    buffer
        .try_reserve_exact(size)
        .map_err(|_| CliError::runtime(format!("could not allocate {size} bytes")))?;

    let mut value = 0x6d2b_79f5u32;
    for _ in 0..size {
        value = value.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        buffer.push((value >> 24) as u8);
    }

    Ok(buffer)
}

fn parse_usize(value: &str, label: &str) -> Result<usize, CliError> {
    value
        .parse()
        .map_err(|_| CliError::usage(format!("{label} must be a non-negative integer")))
}

fn parse_u64(value: &str, label: &str) -> Result<u64, CliError> {
    value
        .parse()
        .map_err(|_| CliError::usage(format!("{label} must be a non-negative integer")))
}

fn checksum_file(path: &Path) -> Result<u32, CliError> {
    checksum_file_with_size(path).map(|(checksum, _)| checksum)
}

/// Returns the checksum together with the number of bytes it covers, so that
/// callers compare sizes against the data actually read rather than metadata
/// taken at a different moment.
fn checksum_file_with_size(path: &Path) -> Result<(u32, u64), CliError> {
    // No BufReader: reads already go straight into a 1 MiB buffer.
    let file = File::open(path)
        .map_err(|source| CliError::runtime(format!("{}: {source}", path.display())))?;
    checksum_reader_with_size(file).map_err(|error| error.with_context(path.display()))
}

fn checksum_reader<R: Read>(reader: R) -> Result<u32, CliError> {
    checksum_reader_with_size(reader).map(|(checksum, _)| checksum)
}

thread_local! {
    /// Read buffer reused across inputs. A fresh zeroed 1 MiB buffer per file
    /// costs a 1 MiB memset (and with musl an mmap/munmap pair), which
    /// dominated manifest creation for trees of many small files.
    static READ_BUFFER: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

fn checksum_reader_with_size<R: Read>(reader: R) -> Result<(u32, u64), CliError> {
    READ_BUFFER.with_borrow_mut(|buffer| {
        if buffer.is_empty() {
            buffer.resize(BUFFER_SIZE, 0);
        }
        checksum_reader_into(reader, buffer)
    })
}

fn checksum_reader_into<R: Read>(mut reader: R, buffer: &mut [u8]) -> Result<(u32, u64), CliError> {
    let mut checksum = 0;
    let mut size = 0u64;

    loop {
        let read = match reader.read(buffer) {
            Ok(read) => read,
            // A signal arriving mid-read is not a failure; retry the read.
            Err(source) if source.kind() == ErrorKind::Interrupted => continue,
            Err(source) => return Err(CliError::runtime(format!("read failed: {source}"))),
        };
        if read == 0 {
            return Ok((checksum, size));
        }

        checksum = crc32c_with_seed(checksum, &buffer[..read]);
        size += read as u64;
    }
}

/// Formats one `crc32c` output line using the coreutils `*sum` convention:
/// names containing a backslash, newline, or carriage return are escaped and
/// the line is prefixed with `\`, so every result occupies exactly one line.
fn format_checksum_line(checksum: u32, name: &str) -> String {
    let (prefix, [name]) = escape_output_fields([name]);
    format!("{prefix}{checksum:08x}  {name}")
}

/// Formats one `manifest verify` result line, such as `OK      path` or
/// `FAILED  path  reason`, escaped like [`format_checksum_line`]. The reason
/// is escaped too because it can embed the path.
fn format_status_line(status: &str, path: &str, reason: Option<&str>) -> String {
    match reason {
        None => {
            let (prefix, [path]) = escape_output_fields([path]);
            format!("{prefix}{status:<7} {path}")
        }
        Some(reason) => {
            let (prefix, [path, reason]) = escape_output_fields([path, reason]);
            format!("{prefix}{status:<7} {path}  {reason}")
        }
    }
}

/// Escapes backslash, newline, and carriage return in every field when any
/// field needs it, returning the `\` line prefix that marks an escaped line.
fn escape_output_fields<const N: usize>(fields: [&str; N]) -> (&'static str, [Cow<'_, str>; N]) {
    if !fields
        .iter()
        .any(|field| field.contains(['\\', '\n', '\r']))
    {
        return ("", fields.map(Cow::Borrowed));
    }

    let escaped = fields.map(|field| {
        let mut escaped = String::with_capacity(field.len() + 2);
        for character in field.chars() {
            match character {
                '\\' => escaped.push_str("\\\\"),
                '\n' => escaped.push_str("\\n"),
                '\r' => escaped.push_str("\\r"),
                character => escaped.push(character),
            }
        }
        Cow::Owned(escaped)
    });

    ("\\", escaped)
}

fn collect_manifest_entries(root: &Path) -> Result<Vec<ManifestEntry>, CliError> {
    let mut files = Vec::new();
    collect_regular_files(root, &mut files)?;

    let mut entries = Vec::with_capacity(files.len());
    for file in files {
        let relative = file
            .strip_prefix(root)
            .map_err(|source| CliError::runtime(format!("{}: {source}", file.display())))?;
        let relative = path_to_manifest_string(relative)?;
        let (checksum, size) = checksum_file_with_size(&file)?;

        entries.push(ManifestEntry {
            path: relative,
            size,
            crc32c: checksum,
        });
    }

    Ok(entries)
}

/// Collects regular files below `current` in directory order, failing on the
/// first unreadable path so that a manifest is never silently incomplete. The
/// caller sorts the resulting manifest entries once by their UTF-8 path.
fn collect_regular_files(current: &Path, files: &mut Vec<PathBuf>) -> Result<(), CliError> {
    walk_regular_files(current, files, &mut |path, source| {
        Err(CliError::runtime(format!("{}: {source}", path.display())))
    })
}

/// Walks `current` like [`collect_regular_files`], skipping symlinks, but
/// hands each I/O error to `on_error`: returning `Ok` skips the unreadable
/// path and continues, returning `Err` stops the walk.
fn walk_regular_files(
    current: &Path,
    files: &mut Vec<PathBuf>,
    on_error: &mut dyn FnMut(&Path, io::Error) -> Result<(), CliError>,
) -> Result<(), CliError> {
    let entries = match fs::read_dir(current) {
        Ok(entries) => entries,
        Err(source) => return on_error(current, source),
    };
    let mut children = Vec::new();
    for entry in entries {
        match entry {
            Ok(entry) => children.push(entry.path()),
            Err(source) => on_error(current, source)?,
        }
    }

    for path in children {
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(source) => {
                on_error(&path, source)?;
                continue;
            }
        };
        let file_type = metadata.file_type();

        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            walk_regular_files(&path, files, on_error)?;
        } else if file_type.is_file() {
            files.push(path);
        }
    }

    Ok(())
}

fn resolve_manifest_output_path(output: &Path) -> Result<PathBuf, CliError> {
    if output.as_os_str().is_empty() {
        return Err(CliError::runtime("manifest output path must not be empty"));
    }

    if let Ok(metadata) = fs::symlink_metadata(output) {
        if metadata.file_type().is_symlink() {
            return Err(CliError::runtime(format!(
                "manifest output must not be a symlink: {}",
                output.display()
            )));
        }

        return fs::canonicalize(output)
            .map_err(|source| CliError::runtime(format!("{}: {source}", output.display())));
    }

    let file_name = output
        .file_name()
        .ok_or_else(|| CliError::runtime("manifest output path must name a file"))?;
    let parent = output
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let parent = fs::canonicalize(parent)
        .map_err(|source| CliError::runtime(format!("{}: {source}", parent.display())))?;

    Ok(parent.join(file_name))
}

fn ensure_manifest_output_outside_root(root: &Path, output: &Path) -> Result<(), CliError> {
    if output == root || output.starts_with(root) {
        return Err(CliError::runtime(format!(
            "manifest output must be outside scanned root: {}",
            output.display()
        )));
    }

    Ok(())
}

/// Writes the manifest to a temporary file beside `output`, syncs it, and
/// renames it into place, so a crash or full disk never leaves a truncated
/// manifest at `output` (an existing manifest stays intact until replaced).
fn write_manifest(root: &Path, entries: &[ManifestEntry], output: &Path) -> Result<(), CliError> {
    let root = path_to_manifest_string(root)?;
    let file_name = output
        .file_name()
        .ok_or_else(|| CliError::runtime("manifest output path must name a file"))?;
    let directory = output.parent().unwrap_or_else(|| Path::new("."));
    let mut temporary_name = std::ffi::OsString::from(".");
    temporary_name.push(file_name);
    temporary_name.push(format!(".tmp-{}", process::id()));
    let temporary = directory.join(temporary_name);

    // create_new refuses to follow or reuse an existing path at `temporary`.
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|source| CliError::runtime(format!("{}: {source}", temporary.display())))?;

    let result = write_manifest_contents(file, &root, entries)
        .and_then(|()| fs::rename(&temporary, output))
        .and_then(|()| sync_directory(directory));
    if let Err(source) = result {
        let _ = fs::remove_file(&temporary);
        return Err(CliError::runtime(format!("{}: {source}", output.display())));
    }

    Ok(())
}

fn write_manifest_contents(file: File, root: &str, entries: &[ManifestEntry]) -> io::Result<()> {
    let mut writer = BufWriter::new(file);

    writeln!(
        writer,
        "{{\"format\":\"{}\",\"algorithm\":\"{}\",\"root\":\"{}\"}}",
        json_escape(MANIFEST_FORMAT),
        json_escape(MANIFEST_ALGORITHM),
        json_escape(root)
    )?;

    for entry in entries {
        writeln!(
            writer,
            "{{\"path\":\"{}\",\"size\":{},\"crc32c\":\"{:08x}\"}}",
            json_escape(&entry.path),
            entry.size,
            entry.crc32c
        )?;
    }

    let file = writer
        .into_inner()
        .map_err(io::IntoInnerError::into_error)?;
    file.sync_all()
}

/// Persists a rename by syncing its directory; a no-op off Unix, where
/// directories cannot be opened as files.
fn sync_directory(directory: &Path) -> io::Result<()> {
    if cfg!(unix) {
        File::open(directory)?.sync_all()
    } else {
        Ok(())
    }
}

fn read_manifest(path: &Path) -> Result<Manifest, CliError> {
    let file = File::open(path)
        .map_err(|source| CliError::runtime(format!("{}: {source}", path.display())))?;
    let reader = BufReader::new(file);
    let mut lines = reader.lines();

    let Some(header) = lines.next() else {
        return Err(CliError::manifest_parse("manifest is empty"));
    };
    let header = header.map_err(|source| manifest_read_error(path, 1, source))?;
    let header = parse_manifest_header(&header)?;
    let mut entries = Vec::new();
    let mut seen_paths = HashSet::new();

    for (index, line) in lines.enumerate() {
        let line_number = index + 2;
        let line = line.map_err(|source| manifest_read_error(path, line_number, source))?;
        if line.trim().is_empty() {
            return Err(CliError::manifest_parse(format!(
                "{}:{line_number}: blank lines are not allowed",
                path.display()
            )));
        }

        let entry = parse_manifest_entry(&line).map_err(|mut error| {
            error.message = format!("{}:{line_number}: {}", path.display(), error.message);
            error
        })?;
        // Compare normalized components so that spellings such as "a//b" and
        // "a/b" cannot list the same file twice.
        if !seen_paths.insert(normalized_manifest_path(&entry.path)) {
            return Err(CliError::manifest_parse(format!(
                "{}:{line_number}: duplicate manifest path: {}",
                path.display(),
                entry.path
            )));
        }
        entries.push(entry);
    }

    Ok(Manifest {
        root: header.root,
        entries,
    })
}

/// Classifies a failure to read a manifest line: content that is not UTF-8
/// is a malformed manifest (status 2), anything else is an I/O error (1).
fn manifest_read_error(path: &Path, line_number: usize, source: io::Error) -> CliError {
    let message = format!("{}:{line_number}: {source}", path.display());
    if source.kind() == ErrorKind::InvalidData {
        CliError::manifest_parse(message)
    } else {
        CliError::runtime(message)
    }
}

fn parse_manifest_header(line: &str) -> Result<ManifestHeader, CliError> {
    let object = JsonObject::parse(line)?;
    let format = object.required_string("format")?;
    let algorithm = object.required_string("algorithm")?;
    let root = object.required_string("root")?;

    if format != MANIFEST_FORMAT {
        return Err(CliError::manifest_parse(format!(
            "unsupported manifest format: {format}"
        )));
    }
    if algorithm != MANIFEST_ALGORITHM {
        return Err(CliError::manifest_parse(format!(
            "unsupported manifest algorithm: {algorithm}"
        )));
    }

    let root = PathBuf::from(root);
    if !root.is_absolute() {
        return Err(CliError::manifest_parse(
            "manifest root must be an absolute path",
        ));
    }

    Ok(ManifestHeader { root })
}

fn parse_manifest_entry(line: &str) -> Result<ManifestEntry, CliError> {
    let object = JsonObject::parse(line)?;
    let path = object.required_string("path")?;
    validate_manifest_relative_path(path)?;
    let size = object.required_u64("size")?;
    let crc32c = parse_crc32c_hex(object.required_string("crc32c")?)?;

    Ok(ManifestEntry {
        path: path.to_owned(),
        size,
        crc32c,
    })
}

fn verify_manifest_entry(root: &Path, entry: &ManifestEntry) -> VerifyResult {
    let relative = Path::new(&entry.path);
    if let Some(result) = check_manifest_parent_directories(root, relative) {
        return result;
    }

    let path = &root.join(relative);
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return VerifyResult::Missing,
        Err(error) => return VerifyResult::Failed(format!("metadata error: {error}")),
    };

    if metadata.file_type().is_symlink() {
        return VerifyResult::Failed("is a symlink".to_owned());
    }
    if !metadata.is_file() {
        return VerifyResult::Failed("is not a regular file".to_owned());
    }
    if metadata.len() != entry.size {
        return VerifyResult::Failed(format!(
            "size expected {} got {}",
            entry.size,
            metadata.len()
        ));
    }

    let (checksum, size_read) = match checksum_file_with_size(path) {
        Ok(result) => result,
        Err(error) => return VerifyResult::Failed(error.message),
    };
    // The file may have changed between the metadata check and the read.
    if size_read != entry.size {
        return VerifyResult::Failed(format!(
            "size expected {} got {size_read} while reading",
            entry.size
        ));
    }

    if checksum != entry.crc32c {
        VerifyResult::Failed(format!(
            "crc32c expected {:08x} got {checksum:08x}",
            entry.crc32c
        ))
    } else {
        VerifyResult::Ok
    }
}

/// Rejects entries whose directories below the root are symlinks or are not
/// directories. Manifest creation never descends through symlinks, so verify
/// must not follow one to a file outside the recorded tree.
fn check_manifest_parent_directories(root: &Path, relative: &Path) -> Option<VerifyResult> {
    let parent = relative.parent()?;
    let mut current = root.to_path_buf();

    for component in parent.components() {
        current.push(component);
        let metadata = match fs::symlink_metadata(&current) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Some(VerifyResult::Missing);
            }
            Err(error) => {
                return Some(VerifyResult::Failed(format!("metadata error: {error}")));
            }
        };
        let directory = current.strip_prefix(root).unwrap_or(&current).display();

        if metadata.file_type().is_symlink() {
            return Some(VerifyResult::Failed(format!(
                "parent directory is a symlink: {directory}"
            )));
        }
        if !metadata.is_dir() {
            return Some(VerifyResult::Failed(format!(
                "parent is not a directory: {directory}"
            )));
        }
    }

    None
}

fn validate_manifest_relative_path(path: &str) -> Result<(), CliError> {
    if path.is_empty() {
        return Err(CliError::manifest_parse("manifest path must not be empty"));
    }

    let path = Path::new(path);
    if path.is_absolute() {
        return Err(CliError::manifest_parse("manifest path must be relative"));
    }

    for component in path.components() {
        match component {
            Component::Normal(_) => {}
            Component::CurDir => {
                return Err(CliError::manifest_parse(
                    "manifest path must not contain current directory components",
                ));
            }
            Component::ParentDir => {
                return Err(CliError::manifest_parse(
                    "manifest path must not contain parent components",
                ));
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(CliError::manifest_parse("manifest path must be relative"));
            }
        }
    }

    Ok(())
}

/// Parses a manifest checksum. Hex digits are accepted in either case so that
/// manifests edited or produced by other tools compare by value, not spelling.
fn normalized_manifest_path(path: &str) -> PathBuf {
    Path::new(path).components().collect()
}

fn parse_crc32c_hex(value: &str) -> Result<u32, CliError> {
    if value.len() == 8 && value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        u32::from_str_radix(value, 16).map_err(|_| {
            CliError::manifest_parse("crc32c must be exactly 8 hexadecimal characters")
        })
    } else {
        Err(CliError::manifest_parse(
            "crc32c must be exactly 8 hexadecimal characters",
        ))
    }
}

fn path_to_manifest_string(path: &Path) -> Result<String, CliError> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| CliError::runtime(format!("{} is not valid UTF-8", path.display())))
}

fn json_escape(value: &str) -> String {
    let mut escaped = String::new();

    for character in value.chars() {
        match character {
            '"' => escaped.push_str("\\\""),
            '\\' => escaped.push_str("\\\\"),
            '\u{08}' => escaped.push_str("\\b"),
            '\u{0c}' => escaped.push_str("\\f"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            character if character < ' ' => {
                escaped.push_str(&format!("\\u{:04x}", character as u32));
            }
            character => escaped.push(character),
        }
    }

    escaped
}

/// Removes the first `--`, the conventional end-of-options marker, so that
/// later arguments are taken literally even if they look like options.
/// `crc32c` takes no options, so the marker can appear anywhere, as with
/// coreutils `*sum` tools.
fn without_end_of_options_marker(args: &[String]) -> Vec<&String> {
    let mut seen_marker = false;
    args.iter()
        .filter(|arg| {
            if !seen_marker && arg.as_str() == "--" {
                seen_marker = true;
                false
            } else {
                true
            }
        })
        .collect()
}

/// Converts command-line arguments to UTF-8 strings.
///
/// `env::args` panics on an argument that is not valid UTF-8, such as a file
/// name in a legacy encoding. Report it as invalid input instead; v0.1 keeps
/// paths UTF-8 only, matching the manifest format.
fn utf8_args(args: impl IntoIterator<Item = OsString>) -> Result<Vec<String>, CliError> {
    args.into_iter()
        .enumerate()
        .map(|(index, arg)| {
            arg.into_string().map_err(|arg| {
                CliError::invalid_input(format!(
                    "argument {} is not valid UTF-8: {:?}",
                    index + 1,
                    arg.to_string_lossy()
                ))
            })
        })
        .collect()
}

fn require_no_extra_args(args: &[String], command: &str) -> Result<(), CliError> {
    if args.is_empty() {
        Ok(())
    } else {
        Err(CliError::usage(format!(
            "{command} does not accept extra arguments"
        )))
    }
}

fn yes_no(value: bool) -> &'static str {
    if value {
        "yes"
    } else {
        "no"
    }
}

fn deb_arch() -> &'static str {
    // Keep this subprocess-free so newer glibc process-spawn symbols do not
    // raise the runtime requirement of release binaries.
    match env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "amd64",
        "x86" => "i386",
        "arm" => "armhf",
        other => other,
    }
}

const USAGE: &str = "\
Usage:
  rpichecksum info
  rpichecksum crc32c FILE...
  rpichecksum crc32c -
  rpichecksum manifest create PATH --output FILE
  rpichecksum manifest verify FILE [--root DIR] [--strict]
  rpichecksum bench --size BYTES --iterations N [--runs N] [--compare]
  rpichecksum --help | --version";

fn print_usage() -> Result<(), CliError> {
    outln!("{USAGE}");
    Ok(())
}

#[derive(Debug)]
struct CliError {
    exit_code: i32,
    message: String,
    /// Print the usage text after the message: set for errors in how the
    /// command line was written, where the synopsis helps fix it.
    show_usage: bool,
}

impl CliError {
    fn usage(message: impl Into<String>) -> Self {
        Self {
            exit_code: 2,
            message: message.into(),
            show_usage: true,
        }
    }

    fn runtime(message: impl Into<String>) -> Self {
        Self {
            exit_code: 1,
            message: message.into(),
            show_usage: false,
        }
    }

    /// Invalid input other than the command line, such as a malformed
    /// manifest or environment variable: status 2 without the usage text.
    fn invalid_input(message: impl Into<String>) -> Self {
        Self {
            exit_code: 2,
            message: message.into(),
            show_usage: false,
        }
    }

    fn manifest_parse(message: impl Into<String>) -> Self {
        Self::invalid_input(message)
    }

    fn stdout(error: io::Error) -> Self {
        if error.kind() == ErrorKind::BrokenPipe {
            Self::quiet(BROKEN_PIPE_EXIT_CODE)
        } else {
            Self::runtime(format!("write to stdout failed: {error}"))
        }
    }

    /// Prefixes the message with what failed, such as a path, keeping the code.
    fn with_context(mut self, context: impl std::fmt::Display) -> Self {
        self.message = format!("{context}: {}", self.message);
        self
    }

    fn quiet(exit_code: i32) -> Self {
        Self {
            exit_code,
            message: String::new(),
            show_usage: false,
        }
    }
}

impl std::fmt::Display for CliError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.message)
    }
}

#[derive(Debug)]
struct Manifest {
    root: PathBuf,
    entries: Vec<ManifestEntry>,
}

#[derive(Debug)]
struct ManifestHeader {
    root: PathBuf,
}

#[derive(Debug)]
struct ManifestEntry {
    path: String,
    size: u64,
    crc32c: u32,
}

#[derive(Debug)]
enum VerifyResult {
    Ok,
    Missing,
    Failed(String),
}

#[derive(Debug)]
struct ExtraFiles {
    extra: Vec<String>,
    /// Paths the strict walk could not read, with the reason.
    unreadable: Vec<(String, String)>,
}

#[derive(Debug)]
struct VerifyArgs {
    manifest: String,
    root: Option<String>,
    strict: bool,
}

#[derive(Debug)]
struct BenchArgs {
    size: usize,
    iterations: u64,
    runs: usize,
    compare: bool,
}

#[derive(Debug)]
struct BenchResult {
    label: &'static str,
    backend: Crc32cBackend,
    size: usize,
    iterations: u64,
    runs: usize,
    checksum: u32,
    /// Median over all runs.
    elapsed_ms: f64,
    /// Median over all runs.
    throughput_mib_s: f64,
    throughput_mib_s_min: f64,
    throughput_mib_s_max: f64,
}

#[derive(Debug)]
struct JsonObject<'a> {
    entries: Vec<(String, JsonValue<'a>)>,
}

#[derive(Debug)]
enum JsonValue<'a> {
    String(String),
    Number(&'a str),
}

impl<'a> JsonObject<'a> {
    fn parse(input: &'a str) -> Result<Self, CliError> {
        let mut parser = JsonParser { input, offset: 0 };
        parser.parse_object()
    }

    fn required_string(&self, key: &str) -> Result<&str, CliError> {
        match self.get(key) {
            Some(JsonValue::String(value)) => Ok(value),
            Some(_) => Err(CliError::manifest_parse(format!(
                "{key} must be a JSON string"
            ))),
            None => Err(CliError::manifest_parse(format!("missing {key}"))),
        }
    }

    fn required_u64(&self, key: &str) -> Result<u64, CliError> {
        match self.get(key) {
            Some(JsonValue::Number(value)) => value
                .parse()
                .map_err(|_| CliError::manifest_parse(format!("{key} must be a u64"))),
            Some(_) => Err(CliError::manifest_parse(format!(
                "{key} must be a JSON number"
            ))),
            None => Err(CliError::manifest_parse(format!("missing {key}"))),
        }
    }

    fn get(&self, key: &str) -> Option<&JsonValue<'a>> {
        self.entries
            .iter()
            .find(|(entry_key, _)| entry_key == key)
            .map(|(_, value)| value)
    }
}

struct JsonParser<'a> {
    input: &'a str,
    offset: usize,
}

impl<'a> JsonParser<'a> {
    fn parse_object(&mut self) -> Result<JsonObject<'a>, CliError> {
        self.skip_whitespace();
        self.expect_byte(b'{')?;
        let mut entries = Vec::new();

        loop {
            self.skip_whitespace();
            if self.consume_byte(b'}') {
                break;
            }

            let key = self.parse_string()?;
            if entries.iter().any(|(existing, _)| *existing == key) {
                return Err(CliError::manifest_parse(format!(
                    "duplicate JSON key: {key}"
                )));
            }
            self.skip_whitespace();
            self.expect_byte(b':')?;
            self.skip_whitespace();
            let value = self.parse_value()?;
            entries.push((key, value));

            self.skip_whitespace();
            if self.consume_byte(b',') {
                continue;
            }
            self.expect_byte(b'}')?;
            break;
        }

        self.skip_whitespace();
        if self.offset != self.input.len() {
            return Err(CliError::manifest_parse("trailing data after JSON object"));
        }

        Ok(JsonObject { entries })
    }

    fn parse_value(&mut self) -> Result<JsonValue<'a>, CliError> {
        match self.peek_byte() {
            Some(b'"') => Ok(JsonValue::String(self.parse_string()?)),
            Some(byte) if byte.is_ascii_digit() => Ok(JsonValue::Number(self.parse_number()?)),
            _ => Err(CliError::manifest_parse("unsupported JSON value")),
        }
    }

    fn parse_string(&mut self) -> Result<String, CliError> {
        self.expect_byte(b'"')?;
        let mut value = String::new();

        while let Some(byte) = self.next_byte() {
            match byte {
                b'"' => return Ok(value),
                b'\\' => value.push(self.parse_escape()?),
                byte if byte < 0x20 => {
                    return Err(CliError::manifest_parse("control character in JSON string"));
                }
                _ => {
                    let start = self.offset - 1;
                    let character = self.input[start..]
                        .chars()
                        .next()
                        .ok_or_else(|| CliError::manifest_parse("invalid UTF-8 string"))?;
                    self.offset = start + character.len_utf8();
                    value.push(character);
                }
            }
        }

        Err(CliError::manifest_parse("unterminated JSON string"))
    }

    fn parse_escape(&mut self) -> Result<char, CliError> {
        match self.next_byte() {
            Some(b'"') => Ok('"'),
            Some(b'\\') => Ok('\\'),
            Some(b'/') => Ok('/'),
            Some(b'b') => Ok('\u{08}'),
            Some(b'f') => Ok('\u{0c}'),
            Some(b'n') => Ok('\n'),
            Some(b'r') => Ok('\r'),
            Some(b't') => Ok('\t'),
            Some(b'u') => self.parse_unicode_escape(),
            _ => Err(CliError::manifest_parse("invalid JSON escape")),
        }
    }

    /// Decodes the `XXXX` after `\u`, combining a UTF-16 surrogate pair
    /// (`\uD83D\uDE00`) into one scalar value as other JSON encoders emit.
    fn parse_unicode_escape(&mut self) -> Result<char, CliError> {
        let first = self.parse_hex4()?;
        let value = match first {
            0xd800..=0xdbff => {
                if !(self.consume_byte(b'\\') && self.consume_byte(b'u')) {
                    return Err(CliError::manifest_parse("unpaired UTF-16 surrogate"));
                }
                let second = self.parse_hex4()?;
                if !(0xdc00..=0xdfff).contains(&second) {
                    return Err(CliError::manifest_parse("unpaired UTF-16 surrogate"));
                }
                0x10000 + ((first - 0xd800) << 10) + (second - 0xdc00)
            }
            0xdc00..=0xdfff => {
                return Err(CliError::manifest_parse("unpaired UTF-16 surrogate"));
            }
            value => value,
        };

        char::from_u32(value).ok_or_else(|| CliError::manifest_parse("invalid unicode scalar"))
    }

    fn parse_hex4(&mut self) -> Result<u32, CliError> {
        let mut value = 0u32;

        for _ in 0..4 {
            let Some(byte) = self.next_byte() else {
                return Err(CliError::manifest_parse("unterminated unicode escape"));
            };
            let Some(digit) = (byte as char).to_digit(16) else {
                return Err(CliError::manifest_parse("invalid unicode escape"));
            };
            value = (value << 4) | digit;
        }

        Ok(value)
    }

    fn parse_number(&mut self) -> Result<&'a str, CliError> {
        let start = self.offset;
        while matches!(self.peek_byte(), Some(byte) if byte.is_ascii_digit()) {
            self.offset += 1;
        }

        let number = &self.input[start..self.offset];
        // JSON forbids leading zeros: "0" is valid, "007" is not.
        if number.len() > 1 && number.starts_with('0') {
            return Err(CliError::manifest_parse(
                "JSON numbers must not have leading zeros",
            ));
        }

        Ok(number)
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.peek_byte(), Some(b' ' | b'\n' | b'\r' | b'\t')) {
            self.offset += 1;
        }
    }

    fn expect_byte(&mut self, expected: u8) -> Result<(), CliError> {
        match self.next_byte() {
            Some(byte) if byte == expected => Ok(()),
            _ => Err(CliError::manifest_parse(format!(
                "expected '{}'",
                expected as char
            ))),
        }
    }

    fn consume_byte(&mut self, expected: u8) -> bool {
        if self.peek_byte() == Some(expected) {
            self.offset += 1;
            true
        } else {
            false
        }
    }

    fn peek_byte(&self) -> Option<u8> {
        self.input.as_bytes().get(self.offset).copied()
    }

    fn next_byte(&mut self) -> Option<u8> {
        let byte = self.peek_byte()?;
        self.offset += 1;
        Some(byte)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn json_escape_round_trips_manifest_string_values() {
        let escaped = json_escape("quote\" slash\\ newline\n");
        let line = format!("{{\"value\":\"{escaped}\"}}");
        let object = JsonObject::parse(&line).unwrap();
        assert_eq!(
            object.required_string("value").unwrap(),
            "quote\" slash\\ newline\n"
        );
    }

    #[test]
    fn json_numbers_reject_leading_zeros() {
        for size in ["0", "7", "10", "18446744073709551615"] {
            let line = format!("{{\"path\":\"x\",\"size\":{size},\"crc32c\":\"00000000\"}}");
            assert_eq!(parse_manifest_entry(&line).unwrap().size.to_string(), size);
        }

        for size in ["00", "007"] {
            let line = format!("{{\"path\":\"x\",\"size\":{size},\"crc32c\":\"00000000\"}}");
            let error = parse_manifest_entry(&line).unwrap_err();
            assert_eq!(error.exit_code, 2, "size={size}");
            assert!(error.message.contains("leading zeros"), "size={size}");
        }
    }

    #[test]
    fn json_strings_decode_surrogate_pairs() {
        let object = JsonObject::parse(r#"{"value":"\uD83D\ude00 \u00e9"}"#).unwrap();
        assert_eq!(object.required_string("value").unwrap(), "\u{1f600} \u{e9}");
    }

    #[test]
    fn json_strings_reject_unpaired_surrogates() {
        for value in [r"\uD83D", r"\uD83Dx", r"\uD83D\u0041", r"\uDE00"] {
            let line = format!(r#"{{"value":"{value}"}}"#);
            let error = JsonObject::parse(&line).unwrap_err();
            assert_eq!(error.exit_code, 2, "value={value}");
            assert!(error.message.contains("surrogate"), "value={value}");
        }
    }

    #[test]
    fn manifest_rejects_parent_paths() {
        let error = parse_manifest_entry("{\"path\":\"../x\",\"size\":1,\"crc32c\":\"00000000\"}")
            .unwrap_err();
        assert_eq!(error.exit_code, 2);
    }

    #[test]
    fn manifest_crc32c_is_parsed_case_insensitively() {
        let lower =
            parse_manifest_entry("{\"path\":\"x\",\"size\":9,\"crc32c\":\"e3069283\"}").unwrap();
        let upper =
            parse_manifest_entry("{\"path\":\"x\",\"size\":9,\"crc32c\":\"E3069283\"}").unwrap();
        assert_eq!(lower.crc32c, 0xe306_9283);
        assert_eq!(upper.crc32c, 0xe306_9283);
    }

    #[test]
    fn manifest_rejects_malformed_crc32c() {
        for value in ["", "e306928", "e30692830", "+3069283", "e306928g"] {
            let line = format!("{{\"path\":\"x\",\"size\":9,\"crc32c\":\"{value}\"}}");
            let error = parse_manifest_entry(&line).unwrap_err();
            assert_eq!(error.exit_code, 2, "value={value:?}");
        }
    }

    #[test]
    fn manifest_verify_accepts_uppercase_crc32c() {
        let fixture = TestFixture::new("uppercase-crc32c");
        let root = fixture.path.join("data");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("vector.txt"), b"123456789").unwrap();
        let manifest = fixture.path.join("manifest.jsonl");

        create_manifest_for_test(&root, &manifest);
        let contents = fs::read_to_string(&manifest).unwrap();
        assert!(contents.contains("e3069283"));
        fs::write(&manifest, contents.replace("e3069283", "E3069283")).unwrap();

        cmd_manifest_verify(&[manifest.display().to_string()]).unwrap();
    }

    #[test]
    fn json_object_rejects_duplicate_keys() {
        let error = parse_manifest_entry(
            "{\"path\":\"a\",\"path\":\"b\",\"size\":1,\"crc32c\":\"00000000\"}",
        )
        .unwrap_err();
        assert_eq!(error.exit_code, 2);
        assert!(error.message.contains("duplicate JSON key: path"));
    }

    #[test]
    fn manifest_rejects_duplicate_paths() {
        let fixture = TestFixture::new("duplicate-paths");
        let manifest = fixture.path.join("manifest.jsonl");

        for duplicate in ["a/b", "a//b", "a/b/"] {
            fs::write(
                &manifest,
                format!(
                    "{{\"format\":\"{MANIFEST_FORMAT}\",\"algorithm\":\"{MANIFEST_ALGORITHM}\",\"root\":\"/\"}}\n\
                     {{\"path\":\"a/b\",\"size\":1,\"crc32c\":\"00000000\"}}\n\
                     {{\"path\":\"{duplicate}\",\"size\":1,\"crc32c\":\"00000000\"}}\n"
                ),
            )
            .unwrap();

            let error = read_manifest(&manifest).unwrap_err();
            assert_eq!(error.exit_code, 2, "duplicate={duplicate:?}");
            assert!(
                error.message.contains(":3: duplicate manifest path"),
                "duplicate={duplicate:?} message={}",
                error.message
            );
        }
    }

    #[test]
    fn checksum_line_leaves_plain_names_unescaped() {
        assert_eq!(
            format_checksum_line(0xe306_9283, "dir/file name.txt"),
            "e3069283  dir/file name.txt"
        );
        assert_eq!(format_checksum_line(0, "-"), "00000000  -");
    }

    #[test]
    fn checksum_line_escapes_names_like_coreutils() {
        assert_eq!(
            format_checksum_line(0xc1d0_4330, "n\nl"),
            "\\c1d04330  n\\nl"
        );
        assert_eq!(
            format_checksum_line(0xc1d0_4330, "a\\b\rc"),
            "\\c1d04330  a\\\\b\\rc"
        );
    }

    #[test]
    fn stdout_broken_pipe_exits_quietly() {
        let error = CliError::stdout(io::Error::from(ErrorKind::BrokenPipe));
        assert_eq!(error.exit_code, BROKEN_PIPE_EXIT_CODE);
        assert!(error.message.is_empty());
    }

    #[test]
    fn stdout_other_write_errors_are_reported() {
        let error = CliError::stdout(io::Error::from(ErrorKind::StorageFull));
        assert_eq!(error.exit_code, 1);
        assert!(error.message.starts_with("write to stdout failed:"));
    }

    #[test]
    fn status_lines_keep_the_column_layout() {
        assert_eq!(format_status_line("OK", "a/b", None), "OK      a/b");
        assert_eq!(format_status_line("MISSING", "a/b", None), "MISSING a/b");
        assert_eq!(format_status_line("EXTRA", "a/b", None), "EXTRA   a/b");
        assert_eq!(
            format_status_line("FAILED", "a/b", Some("is a symlink")),
            "FAILED  a/b  is a symlink"
        );
    }

    #[test]
    fn status_lines_escape_path_and_reason() {
        assert_eq!(format_status_line("OK", "n\nl", None), "\\OK      n\\nl");
        // A reason that embeds the path must not break the line either.
        assert_eq!(
            format_status_line("FAILED", "a\\b", Some("/r/a\\b: denied\r")),
            "\\FAILED  a\\\\b  /r/a\\\\b: denied\\r"
        );
        assert_eq!(
            format_status_line("FAILED", "plain", Some("bad\nreason")),
            "\\FAILED  plain  bad\\nreason"
        );
    }

    #[test]
    fn utf8_args_pass_valid_arguments_through() {
        let args = utf8_args(["crc32c", "café.txt"].map(OsString::from)).unwrap();
        assert_eq!(args, ["crc32c", "café.txt"]);
    }

    #[cfg(unix)]
    #[test]
    fn utf8_args_reject_invalid_arguments() {
        use std::os::unix::ffi::OsStringExt;

        let args = [
            OsString::from("crc32c"),
            OsString::from_vec(b"bad\xffname".to_vec()),
        ];
        let error = utf8_args(args).unwrap_err();

        assert_eq!(error.exit_code, 2);
        assert!(!error.show_usage);
        assert_eq!(
            error.message,
            "argument 2 is not valid UTF-8: \"bad\u{fffd}name\""
        );
    }

    #[test]
    fn only_command_line_errors_show_usage() {
        assert!(CliError::usage("bad").show_usage);
        assert!(!CliError::manifest_parse("bad").show_usage);
        assert!(!CliError::invalid_input("bad").show_usage);
        assert!(!CliError::runtime("bad").show_usage);
        assert_eq!(CliError::invalid_input("bad").exit_code, 2);
    }

    #[test]
    fn bench_parser_accepts_compare() {
        let args = parse_bench_args(&[
            "--size".to_owned(),
            "1024".to_owned(),
            "--iterations".to_owned(),
            "10".to_owned(),
            "--compare".to_owned(),
        ])
        .unwrap();
        assert_eq!(args.size, 1024);
        assert_eq!(args.iterations, 10);
        assert_eq!(args.runs, DEFAULT_BENCH_RUNS);
        assert!(args.compare);
    }

    #[test]
    fn bench_parser_accepts_runs_and_rejects_zero() {
        let args = |runs: &str| {
            ["--size", "1", "--iterations", "1", "--runs", runs]
                .iter()
                .map(|arg| (*arg).to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(parse_bench_args(&args("3")).unwrap().runs, 3);
        assert_eq!(parse_bench_args(&args("0")).unwrap_err().exit_code, 2);
    }

    #[test]
    fn median_duration_handles_odd_and_even_counts() {
        let ms = Duration::from_millis;
        assert_eq!(median_duration(&[ms(5)]), ms(5));
        assert_eq!(median_duration(&[ms(1), ms(2), ms(9)]), ms(2));
        assert_eq!(median_duration(&[ms(1), ms(3), ms(5), ms(9)]), ms(4));
    }

    #[test]
    fn bench_checksum_is_identical_across_runs() {
        let buffer = deterministic_buffer(4096).unwrap();
        let bench = |runs| BenchArgs {
            size: buffer.len(),
            iterations: 3,
            runs,
            compare: false,
        };
        let one = run_bench_case("test", Crc32cBackend::Scalar, &buffer, &bench(1));
        let many = run_bench_case("test", Crc32cBackend::Scalar, &buffer, &bench(4));
        assert_eq!(one.checksum, many.checksum);
        assert!(many.throughput_mib_s_min <= many.throughput_mib_s);
        assert!(many.throughput_mib_s <= many.throughput_mib_s_max);
    }

    #[test]
    fn checksum_reader_retries_interrupted_reads() {
        struct InterruptingReader {
            data: Cursor<Vec<u8>>,
            interrupt_next: bool,
        }

        impl Read for InterruptingReader {
            fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
                self.interrupt_next = !self.interrupt_next;
                if self.interrupt_next {
                    return Err(io::Error::from(ErrorKind::Interrupted));
                }
                // Return short reads so the interruption recurs between chunks.
                let limit = buffer.len().min(7);
                self.data.read(&mut buffer[..limit])
            }
        }

        let data = deterministic_buffer(100).unwrap();
        let reader = InterruptingReader {
            data: Cursor::new(data.clone()),
            interrupt_next: false,
        };

        assert_eq!(
            checksum_reader(reader).unwrap(),
            rpichecksum_core::crc32c(&data)
        );
    }

    #[cfg(unix)]
    #[test]
    fn read_errors_name_the_file_and_cause() {
        let fixture = TestFixture::new("read-error-context");
        // Opening a directory succeeds on Unix, but reading it fails (EISDIR).
        let error = checksum_file(&fixture.path).unwrap_err();

        assert_eq!(error.exit_code, 1);
        assert!(
            error
                .message
                .starts_with(&format!("{}: read failed:", fixture.path.display())),
            "message={}",
            error.message
        );
    }

    #[cfg(unix)]
    #[test]
    fn manifest_verify_reports_the_read_failure_reason() {
        use std::os::unix::fs::PermissionsExt;

        let fixture = TestFixture::new("verify-read-error");
        let root = fixture.path.join("data");
        fs::create_dir(&root).unwrap();
        let file = root.join("item.txt");
        fs::write(&file, b"stable").unwrap();
        let manifest_path = fixture.path.join("manifest.jsonl");
        create_manifest_for_test(&root, &manifest_path);
        let manifest = read_manifest(&manifest_path).unwrap();

        fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
        if File::open(&file).is_ok() {
            // Running as root: permissions do not restrict reads.
            return;
        }

        let result = verify_manifest_entry(&manifest.root, &manifest.entries[0]);
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
        match result {
            VerifyResult::Failed(reason) => {
                assert!(reason.contains("Permission denied"), "reason={reason}");
            }
            other => panic!("expected failure, got {other:?}"),
        }
    }

    #[test]
    fn crc32c_continues_past_unreadable_inputs_and_fails() {
        let fixture = TestFixture::new("crc32c-continue");
        let readable = fixture.path.join("readable.txt");
        fs::write(&readable, b"123456789").unwrap();
        let missing = fixture.path.join("missing.txt");

        let error = cmd_crc32c(&[
            missing.display().to_string(),
            readable.display().to_string(),
        ])
        .unwrap_err();

        // The per-file error was already reported; only the status remains.
        assert_eq!(error.exit_code, 1);
        assert!(error.message.is_empty());
        cmd_crc32c(&[readable.display().to_string()]).unwrap();
    }

    #[test]
    fn checksum_reader_counts_bytes_read() {
        for len in [
            0,
            1,
            BUFFER_SIZE - 1,
            BUFFER_SIZE,
            BUFFER_SIZE + 1,
            BUFFER_SIZE + 17,
            BUFFER_SIZE * 2 + 17,
        ] {
            let data = deterministic_buffer(len).unwrap();
            let (checksum, size) = checksum_reader_with_size(Cursor::new(&data)).unwrap();
            assert_eq!(checksum, rpichecksum_core::crc32c(&data), "len={len}");
            assert_eq!(size, len as u64, "len={len}");
        }
    }

    #[test]
    fn missing_manifest_is_a_runtime_error() {
        let fixture = TestFixture::new("missing-manifest");
        let error = read_manifest(&fixture.path.join("absent.jsonl")).unwrap_err();
        assert_eq!(error.exit_code, 1);
    }

    #[test]
    fn non_utf8_manifest_is_a_parse_error() {
        let fixture = TestFixture::new("non-utf8-manifest");
        let manifest = fixture.path.join("manifest.jsonl");
        fs::write(&manifest, b"\xff\n").unwrap();

        let error = read_manifest(&manifest).unwrap_err();
        assert_eq!(error.exit_code, 2);
        assert!(error.message.contains(":1:"), "message={}", error.message);
    }

    #[test]
    fn manifest_entries_are_sorted_by_path_string() {
        let fixture = TestFixture::new("sorted-entries");
        let root = fixture.path.join("data");
        fs::create_dir_all(root.join("a")).unwrap();
        fs::write(root.join("a/b"), b"1").unwrap();
        fs::write(root.join("a-b"), b"2").unwrap();
        fs::write(root.join("B"), b"3").unwrap();
        let manifest = fixture.path.join("manifest.jsonl");
        create_manifest_for_test(&root, &manifest);

        let paths: Vec<String> = read_manifest(&manifest)
            .unwrap()
            .entries
            .into_iter()
            .map(|entry| entry.path)
            .collect();
        // Byte order: 'B' < 'a', and '-' (0x2d) < '/' (0x2f).
        assert_eq!(paths, ["B", "a-b", "a/b"]);
    }

    #[test]
    fn manifest_create_replaces_output_without_leaving_temporary_files() {
        let fixture = TestFixture::new("atomic-output");
        let root = fixture.path.join("data");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("item.txt"), b"stable").unwrap();
        let output_dir = fixture.path.join("out");
        fs::create_dir(&output_dir).unwrap();
        let manifest = output_dir.join("manifest.jsonl");
        fs::write(&manifest, b"stale contents").unwrap();

        create_manifest_for_test(&root, &manifest);

        assert_eq!(read_manifest(&manifest).unwrap().entries.len(), 1);
        let names: Vec<_> = fs::read_dir(&output_dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, ["manifest.jsonl"]);
    }

    #[test]
    fn manifest_verify_args_accept_root_in_any_position() {
        for args in [
            ["m.jsonl", "--root", "/data"],
            ["--root", "/data", "m.jsonl"],
        ] {
            let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
            let parsed = parse_manifest_verify_args(&args).unwrap();
            assert_eq!(parsed.manifest, "m.jsonl");
            assert_eq!(parsed.root.as_deref(), Some("/data"));
        }
    }

    #[test]
    fn end_of_options_marker_makes_arguments_literal() {
        let args: Vec<String> = ["--", "--strict"].iter().map(|a| (*a).to_owned()).collect();
        let parsed = parse_manifest_verify_args(&args).unwrap();
        assert_eq!(parsed.manifest, "--strict");
        assert!(!parsed.strict);

        let args: Vec<String> = ["--strict", "--", "--root"]
            .iter()
            .map(|a| (*a).to_owned())
            .collect();
        let parsed = parse_manifest_verify_args(&args).unwrap();
        assert_eq!(parsed.manifest, "--root");
        assert!(parsed.strict);

        let args: Vec<String> = ["a", "--", "--", "b"]
            .iter()
            .map(|a| (*a).to_owned())
            .collect();
        assert_eq!(without_end_of_options_marker(&args), ["a", "--", "b"]);
    }

    #[test]
    fn manifest_verify_args_reject_invalid_usage() {
        for args in [
            &[][..],
            &["--root"][..],
            &["--root", "/data"][..],
            &["a.jsonl", "b.jsonl"][..],
            &["m.jsonl", "--root", "/a", "--root", "/b"][..],
        ] {
            let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
            let error = parse_manifest_verify_args(&args).unwrap_err();
            assert_eq!(error.exit_code, 2, "args={args:?}");
        }
    }

    #[test]
    fn manifest_verify_root_override_checks_a_moved_tree() {
        let fixture = TestFixture::new("root-override");
        let root = fixture.path.join("data");
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("sub/item.txt"), b"stable").unwrap();
        let manifest = fixture.path.join("manifest.jsonl").display().to_string();
        create_manifest_for_test(&root, Path::new(&manifest));

        let moved = fixture.path.join("moved");
        fs::rename(&root, &moved).unwrap();
        let moved = moved.display().to_string();

        assert_eq!(
            cmd_manifest_verify(std::slice::from_ref(&manifest))
                .unwrap_err()
                .exit_code,
            1
        );
        cmd_manifest_verify(&[manifest.clone(), "--root".to_owned(), moved]).unwrap();

        let error = cmd_manifest_verify(&[
            manifest,
            "--root".to_owned(),
            fixture.path.join("absent").display().to_string(),
        ])
        .unwrap_err();
        assert_eq!(error.exit_code, 1);
    }

    #[test]
    fn manifest_verify_args_accept_strict() {
        let args = ["--strict".to_owned(), "m.jsonl".to_owned()];
        let parsed = parse_manifest_verify_args(&args).unwrap();
        assert!(parsed.strict);
        assert!(!parse_manifest_verify_args(&args[1..]).unwrap().strict);
    }

    #[test]
    fn manifest_verify_strict_reports_extra_files() {
        let fixture = TestFixture::new("strict-extra");
        let root = fixture.path.join("data");
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("sub/item.txt"), b"stable").unwrap();
        let manifest_path = fixture.path.join("manifest.jsonl");
        create_manifest_for_test(&root, &manifest_path);
        let manifest_arg = manifest_path.display().to_string();
        let strict = [manifest_arg.clone(), "--strict".to_owned()];

        cmd_manifest_verify(&strict).unwrap();

        fs::write(root.join("sub/new.txt"), b"added").unwrap();
        fs::write(root.join("a.txt"), b"added").unwrap();
        let manifest = read_manifest(&manifest_path).unwrap();
        let found = find_extra_files(&manifest.root, &manifest.entries);
        assert_eq!(found.extra, ["a.txt", "sub/new.txt"]);
        assert!(found.unreadable.is_empty());

        // Extra files fail only in strict mode.
        cmd_manifest_verify(std::slice::from_ref(&manifest_arg)).unwrap();
        assert_eq!(cmd_manifest_verify(&strict).unwrap_err().exit_code, 1);
    }

    #[cfg(unix)]
    #[test]
    fn manifest_verify_strict_ignores_symlinks() {
        use std::os::unix::fs::symlink;

        let fixture = TestFixture::new("strict-symlink");
        let root = fixture.path.join("data");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("item.txt"), b"stable").unwrap();
        let manifest_path = fixture.path.join("manifest.jsonl");
        create_manifest_for_test(&root, &manifest_path);

        symlink(root.join("item.txt"), root.join("link.txt")).unwrap();
        let manifest = read_manifest(&manifest_path).unwrap();
        assert!(find_extra_files(&manifest.root, &manifest.entries)
            .extra
            .is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn manifest_verify_strict_continues_past_unreadable_directories() {
        use std::os::unix::fs::PermissionsExt;

        let fixture = TestFixture::new("strict-unreadable");
        let root = fixture.path.join("data");
        fs::create_dir_all(root.join("locked")).unwrap();
        fs::write(root.join("item.txt"), b"stable").unwrap();
        let manifest_path = fixture.path.join("manifest.jsonl");
        create_manifest_for_test(&root, &manifest_path);
        fs::write(root.join("new.txt"), b"added").unwrap();

        let locked = root.join("locked");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::read_dir(&locked).is_ok() {
            // Running as root: permissions do not restrict reads.
            fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
            return;
        }

        let manifest = read_manifest(&manifest_path).unwrap();
        let found = find_extra_files(&manifest.root, &manifest.entries);
        let strict = [manifest_path.display().to_string(), "--strict".to_owned()];
        let strict_error = cmd_manifest_verify(&strict).unwrap_err();
        let create_error = cmd_manifest_create(&[
            root.display().to_string(),
            "--output".to_owned(),
            fixture.path.join("other.jsonl").display().to_string(),
        ])
        .unwrap_err();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();

        // The walk reported the locked directory and still found new.txt.
        assert_eq!(found.extra, ["new.txt"]);
        assert_eq!(found.unreadable.len(), 1);
        assert_eq!(found.unreadable[0].0, "locked");
        assert!(found.unreadable[0].1.contains("Permission denied"));
        assert_eq!(strict_error.exit_code, 1);
        // Creation still refuses to write a manifest missing a subtree.
        assert_eq!(create_error.exit_code, 1);
        assert!(create_error.message.contains("locked"));
    }

    #[test]
    fn manifest_create_rejects_output_inside_root() {
        let fixture = TestFixture::new("output-inside-root");
        let root = fixture.path.join("data");
        fs::create_dir(&root).unwrap();
        fs::write(root.join("item.txt"), b"stable").unwrap();

        let output = root.join("manifest.jsonl");
        let error = cmd_manifest_create(&[
            root.display().to_string(),
            "--output".to_owned(),
            output.display().to_string(),
        ])
        .unwrap_err();

        assert_eq!(error.exit_code, 1);
        assert!(error.message.contains("outside scanned root"));
    }

    #[test]
    fn manifest_verify_detects_corrupted_file() {
        let fixture = TestFixture::new("corrupted-file");
        let root = fixture.path.join("data");
        fs::create_dir(&root).unwrap();
        let file = root.join("item.txt");
        fs::write(&file, b"stable").unwrap();
        let manifest = fixture.path.join("manifest.jsonl");

        create_manifest_for_test(&root, &manifest);
        cmd_manifest_verify(&[manifest.display().to_string()]).unwrap();

        fs::write(&file, b"changed").unwrap();
        let error = cmd_manifest_verify(&[manifest.display().to_string()]).unwrap_err();

        assert_eq!(error.exit_code, 1);
    }

    #[test]
    fn manifest_verify_detects_missing_file() {
        let fixture = TestFixture::new("missing-file");
        let root = fixture.path.join("data");
        fs::create_dir(&root).unwrap();
        let file = root.join("item.txt");
        fs::write(&file, b"stable").unwrap();
        let manifest = fixture.path.join("manifest.jsonl");

        create_manifest_for_test(&root, &manifest);
        fs::remove_file(&file).unwrap();
        let error = cmd_manifest_verify(&[manifest.display().to_string()]).unwrap_err();

        assert_eq!(error.exit_code, 1);
    }

    #[cfg(unix)]
    #[test]
    fn manifest_verify_rejects_symlinked_parent_directory() {
        use std::os::unix::fs::symlink;

        let fixture = TestFixture::new("symlinked-parent");
        let root = fixture.path.join("data");
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("sub/item.txt"), b"stable").unwrap();
        let manifest = fixture.path.join("manifest.jsonl");
        create_manifest_for_test(&root, &manifest);

        // Replace the directory with a symlink to an identical copy elsewhere:
        // the checksum would match, so only the traversal check can catch it.
        let outside = fixture.path.join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("item.txt"), b"stable").unwrap();
        fs::remove_dir_all(root.join("sub")).unwrap();
        symlink(&outside, root.join("sub")).unwrap();

        let manifest = read_manifest(&manifest).unwrap();
        match verify_manifest_entry(&manifest.root, &manifest.entries[0]) {
            VerifyResult::Failed(reason) => {
                assert_eq!(reason, "parent directory is a symlink: sub");
            }
            other => panic!("expected failure, got {other:?}"),
        }
    }

    #[test]
    fn manifest_verify_reports_non_directory_parent() {
        let fixture = TestFixture::new("file-parent");
        let root = fixture.path.join("data");
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("sub/item.txt"), b"stable").unwrap();
        let manifest = fixture.path.join("manifest.jsonl");
        create_manifest_for_test(&root, &manifest);

        fs::remove_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("sub"), b"not a directory").unwrap();

        let manifest = read_manifest(&manifest).unwrap();
        match verify_manifest_entry(&manifest.root, &manifest.entries[0]) {
            VerifyResult::Failed(reason) => {
                assert_eq!(reason, "parent is not a directory: sub");
            }
            other => panic!("expected failure, got {other:?}"),
        }
    }

    #[test]
    fn manifest_verify_reports_missing_parent_directory_as_missing() {
        let fixture = TestFixture::new("missing-parent");
        let root = fixture.path.join("data");
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("sub/item.txt"), b"stable").unwrap();
        let manifest = fixture.path.join("manifest.jsonl");
        create_manifest_for_test(&root, &manifest);

        fs::remove_dir_all(root.join("sub")).unwrap();

        let manifest = read_manifest(&manifest).unwrap();
        assert!(matches!(
            verify_manifest_entry(&manifest.root, &manifest.entries[0]),
            VerifyResult::Missing
        ));
    }

    #[cfg(unix)]
    #[test]
    fn manifest_paths_must_be_utf8() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;

        let path = PathBuf::from(OsString::from_vec(vec![0xff]));
        let error = path_to_manifest_string(&path).unwrap_err();

        assert_eq!(error.exit_code, 1);
        assert!(error.message.contains("not valid UTF-8"));
    }

    fn create_manifest_for_test(root: &Path, manifest: &Path) {
        cmd_manifest_create(&[
            root.display().to_string(),
            "--output".to_owned(),
            manifest.display().to_string(),
        ])
        .unwrap();
    }

    struct TestFixture {
        path: PathBuf,
    }

    impl TestFixture {
        fn new(name: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path =
                env::temp_dir().join(format!("rpichecksum-{name}-{}-{nanos}", std::process::id()));
            fs::create_dir(&path).unwrap();

            Self { path }
        }
    }

    impl Drop for TestFixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}
