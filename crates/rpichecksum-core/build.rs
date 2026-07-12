fn main() {
    println!("cargo:rustc-check-cfg=cfg(rpichecksum_aarch64_crc_c)");
    println!("cargo:rustc-check-cfg=cfg(rpichecksum_aarch64_pmull_c)");
    println!("cargo:rustc-check-cfg=cfg(rpichecksum_aarch64_pmull_fold1_c)");
    println!("cargo:rustc-check-cfg=cfg(rpichecksum_aarch64_pmull_multi_c)");
    println!("cargo:rustc-check-cfg=cfg(rpichecksum_aarch64_pmull_fusion_c)");
    println!("cargo:rerun-if-changed=c/rpichecksum_crc32c.h");
    println!("cargo:rerun-if-changed=c/crc32c_scalar.c");
    println!("cargo:rerun-if-changed=c/crc32c_aarch64.c");
    println!("cargo:rerun-if-changed=c/pmull_probe_aarch64.c");
    println!("cargo:rerun-if-changed=c/crc32c_pmull_fold1_aarch64.c");
    println!("cargo:rerun-if-changed=c/crc32c_pmull_multi_aarch64.c");
    println!("cargo:rerun-if-changed=c/crc32c_pmull_fusion_aarch64.c");

    cc::Build::new()
        .include("c")
        .file("c/crc32c_scalar.c")
        .compile("rpichecksum_crc32c_scalar");

    if std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("aarch64")
        && std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux")
    {
        let mut build = cc::Build::new();
        build.include("c").file("c/crc32c_aarch64.c");
        build.flag_if_supported("-march=armv8-a+crc");

        match build.try_compile("rpichecksum_crc32c_aarch64") {
            Ok(()) => println!("cargo:rustc-cfg=rpichecksum_aarch64_crc_c"),
            Err(error) => println!("cargo:warning=AArch64 CRC32C C backend disabled: {error}"),
        }

        let mut build = cc::Build::new();
        build.include("c").file("c/pmull_probe_aarch64.c");
        build.flag_if_supported("-march=armv8-a+crypto");

        match build.try_compile("rpichecksum_pmull_probe_aarch64") {
            Ok(()) => println!("cargo:rustc-cfg=rpichecksum_aarch64_pmull_c"),
            Err(error) => println!("cargo:warning=AArch64 PMULL C probe disabled: {error}"),
        }

        let mut build = cc::Build::new();
        build.include("c").file("c/crc32c_pmull_fold1_aarch64.c");
        build.flag_if_supported("-march=armv8-a+crypto+crc");

        match build.try_compile("rpichecksum_crc32c_pmull_fold1_aarch64") {
            Ok(()) => println!("cargo:rustc-cfg=rpichecksum_aarch64_pmull_fold1_c"),
            Err(error) => println!("cargo:warning=AArch64 PMULL fold1 candidate disabled: {error}"),
        }

        let mut build = cc::Build::new();
        build.include("c").file("c/crc32c_pmull_multi_aarch64.c");
        build.flag_if_supported("-march=armv8-a+crypto+crc");

        match build.try_compile("rpichecksum_crc32c_pmull_multi_aarch64") {
            Ok(()) => println!("cargo:rustc-cfg=rpichecksum_aarch64_pmull_multi_c"),
            Err(error) => {
                println!("cargo:warning=AArch64 PMULL multi-fold candidates disabled: {error}")
            }
        }
        let mut build = cc::Build::new();
        build.include("c").file("c/crc32c_pmull_fusion_aarch64.c");
        build.flag_if_supported("-march=armv8-a+crypto+crc");

        match build.try_compile("rpichecksum_crc32c_pmull_fusion_aarch64") {
            Ok(()) => println!("cargo:rustc-cfg=rpichecksum_aarch64_pmull_fusion_c"),
            Err(error) => {
                println!("cargo:warning=AArch64 PMULL fusion candidate disabled: {error}")
            }
        }
    }
}
