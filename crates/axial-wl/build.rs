fn main() {
    println!("cargo::rerun-if-env-changed=AXIAL_PATCHED_SMITHAY");
    println!("cargo::rustc-check-cfg=cfg(smithay_selection_seat)");
    if std::env::var_os("AXIAL_PATCHED_SMITHAY").is_some() {
        println!("cargo::rustc-cfg=smithay_selection_seat");
    }
}
