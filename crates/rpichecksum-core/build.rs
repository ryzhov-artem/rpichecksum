fn main() {
    println!("cargo:rustc-check-cfg=cfg(rpichecksum_aarch64_crc_c)");
    println!("cargo:rerun-if-changed=c/rpichecksum_crc32c.h");
    println!("cargo:rerun-if-changed=c/crc32c_scalar.c");

    cc::Build::new()
        .include("c")
        .file("c/crc32c_scalar.c")
        .compile("rpichecksum_crc32c_scalar");
}
