use std::{env, path::PathBuf, process::Command};

fn main() {
    let shader = "shaders/composite.slang";
    let output =
        PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR is set")).join("composite.spv");
    let status = Command::new("slangc")
        .args([
            shader,
            "-target",
            "spirv",
            "-profile",
            "spirv_1_3",
            "-entry",
            "composite",
            "-stage",
            "compute",
            "-o",
        ])
        .arg(output)
        .status()
        .expect("slangc is required to build Axial");
    assert!(status.success(), "failed to compile {shader}");
    println!("cargo:rerun-if-changed={shader}");
}
