use std::env;
use std::fs::File;
use std::io::{self, BufReader, Read};
use std::path::Path;
use std::process::{self, Command};

use rpichecksum_core::{aarch64_crc_detected, aarch64_pmull_detected, backend, crc32c_with_seed};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const BUFFER_SIZE: usize = 1024 * 1024;

fn main() {
    let code = match run() {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("{error}");
            error.exit_code
        }
    };

    process::exit(code);
}

fn run() -> Result<(), CliError> {
    let mut args = env::args().skip(1);
    let Some(command) = args.next() else {
        return Err(CliError::usage("missing command"));
    };
    let args: Vec<String> = args.collect();

    match command.as_str() {
        "info" => {
            require_no_extra_args(&args, "info")?;
            cmd_info();
            Ok(())
        }
        "crc32c" => cmd_crc32c(&args),
        "-h" | "--help" | "help" => {
            print_usage();
            Ok(())
        }
        other => Err(CliError::usage(format!("unknown command: {other}"))),
    }
}

fn cmd_info() {
    println!("rpichecksum {VERSION}");
    println!("arch: {}", env::consts::ARCH);
    println!("crc32c_backend: {:?}", backend());
    println!("aarch64_crc: {}", yes_no(aarch64_crc_detected()));
    println!("aarch64_pmull: {}", yes_no(aarch64_pmull_detected()));
    println!("deb_arch: {}", deb_arch());
    println!("note: v0.1 uses CRC hardware, not PMULL");
}

fn cmd_crc32c(args: &[String]) -> Result<(), CliError> {
    if args.is_empty() {
        return Err(CliError::usage("crc32c requires at least one file or -"));
    }

    for arg in args {
        let checksum = if arg == "-" {
            checksum_reader(io::stdin().lock())?
        } else {
            checksum_file(Path::new(arg))?
        };

        println!("{checksum:08x}  {arg}");
    }

    Ok(())
}

fn checksum_file(path: &Path) -> Result<u32, CliError> {
    let file = File::open(path)
        .map_err(|source| CliError::runtime(format!("{}: {source}", path.display())))?;
    checksum_reader(BufReader::new(file))
}

fn checksum_reader<R: Read>(mut reader: R) -> Result<u32, CliError> {
    let mut checksum = 0;
    let mut buffer = vec![0; BUFFER_SIZE];

    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|source| CliError::runtime(format!("read failed: {source}")))?;
        if read == 0 {
            return Ok(checksum);
        }

        checksum = crc32c_with_seed(checksum, &buffer[..read]);
    }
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

fn deb_arch() -> String {
    let output = Command::new("dpkg").arg("--print-architecture").output();

    match output {
        Ok(output) if output.status.success() => {
            String::from_utf8_lossy(&output.stdout).trim().to_owned()
        }
        _ => "unknown".to_owned(),
    }
}

fn print_usage() {
    println!("Usage:");
    println!("  rpichecksum info");
    println!("  rpichecksum crc32c FILE...");
    println!("  rpichecksum crc32c -");
}

#[derive(Debug)]
struct CliError {
    exit_code: i32,
    message: String,
}

impl CliError {
    fn usage(message: impl Into<String>) -> Self {
        Self {
            exit_code: 2,
            message: message.into(),
        }
    }

    fn runtime(message: impl Into<String>) -> Self {
        Self {
            exit_code: 1,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for CliError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}", self.message)
    }
}
