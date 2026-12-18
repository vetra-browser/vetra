fn main() {
    println!("cargo:rerun-if-changed=vetra.rc");
    println!("cargo:rerun-if-changed=../../assets/icon.ico");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("vetra.rc", embed_resource::NONE)
            .manifest_required()
            .expect("failed to compile Windows icon resource vetra.rc");
    }
}
