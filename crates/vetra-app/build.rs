use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=vetra.rc");
    println!("cargo:rerun-if-changed=../../assets/icon.ico");

    let target_os = std::env::var("CARGO_CFG_TARGET_OS");
    if target_os.as_deref() == Ok("linux") {
        // Resolve libcef.so and component libffmpeg.so sitting next to the vetra binary.
        println!("cargo:rustc-link-arg=-Wl,-rpath,$ORIGIN");
    }

    if target_os.as_deref() == Ok("windows") {
        let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR must be set by Cargo");
        let major: u16 = std::env::var("CARGO_PKG_VERSION_MAJOR")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let minor: u16 = std::env::var("CARGO_PKG_VERSION_MINOR")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let patch: u16 = std::env::var("CARGO_PKG_VERSION_PATCH")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let pkg_version =
            std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.1.0".to_string());

        let header = format!(
            "#define VETRA_VER_TUPLE {major},{minor},{patch},0\n#define VETRA_VER_STR \"{pkg_version}\\0\"\n"
        );
        std::fs::write(Path::new(&out_dir).join("vetra_version.h"), header)
            .expect("failed to write vetra_version.h");

        embed_resource::compile("vetra.rc", embed_resource::ParamsIncludeDirs(&[&out_dir]))
            .manifest_required()
            .expect("failed to compile Windows resource vetra.rc");
    }
}
