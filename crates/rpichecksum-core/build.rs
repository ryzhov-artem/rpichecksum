use std::env;

fn main() {
    println!("cargo:rustc-check-cfg=cfg(rpichecksum_aarch64_crc_c)");
    println!("cargo:rerun-if-changed=c/rpichecksum_crc32c.h");
    println!("cargo:rerun-if-changed=c/crc32c_scalar.c");
    println!("cargo:rerun-if-changed=c/crc32c_aarch64.c");
    println!("cargo:rerun-if-env-changed=RPICHECKSUM_REQUIRE_AARCH64_CRC");

    cc::Build::new()
        .include("c")
        .file("c/crc32c_scalar.c")
        .compile("rpichecksum_crc32c_scalar");

    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let require_aarch64_crc = env::var("RPICHECKSUM_REQUIRE_AARCH64_CRC").as_deref() == Ok("1");

    if target_arch == "aarch64" && target_os == "linux" {
        let mut build = cc::Build::new();
        build.include("c").file("c/crc32c_aarch64.c");
        // Limit the optional CRC ISA extension to this C compilation unit. Rust
        // and the scalar C backend retain the baseline AArch64 target so the
        // runtime feature check remains meaningful.
        build.flag_if_supported("-march=armv8-a+crc");

        match build.try_compile("rpichecksum_crc32c_aarch64") {
            Ok(()) => println!("cargo:rustc-cfg=rpichecksum_aarch64_crc_c"),
            Err(error) if require_aarch64_crc => {
                panic!("required AArch64 ACLE CRC32C backend could not be compiled: {error}")
            }
            Err(error) => println!("cargo:warning=AArch64 CRC32C C backend disabled: {error}"),
        }
    } else if require_aarch64_crc {
        panic!(
            "required AArch64 ACLE CRC32C backend requested for unsupported target {target_arch}-{target_os}"
        );
    }
}
