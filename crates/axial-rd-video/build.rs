use std::{env, path::PathBuf, process::Command};

fn main() {
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    for name in ["encode", "decode"] {
        let source = format!("src/{name}.slang");
        println!("cargo:rerun-if-changed={source}");
        let status = Command::new("slangc")
            .args([
                "-target", "spirv", "-stage", "compute", "-entry", "main", "-o",
            ])
            .arg(output.join(format!("{name}.spv")))
            .arg(&source)
            .status()
            .expect("install Slang and put slangc on PATH to compile Axial video shaders");
        assert!(status.success(), "slangc failed to compile {source}");
    }
}
