fn main() {
    println!("cargo::rerun-if-env-changed=AXIAL_PATCHED_SMITHAY");
    println!("cargo::rustc-check-cfg=cfg(axial_smithay)");
    if std::env::var_os("AXIAL_PATCHED_SMITHAY").is_some() {
        println!("cargo::rustc-cfg=axial_smithay");
    }
}
