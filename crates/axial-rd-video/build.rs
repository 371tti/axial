use std::{env, path::PathBuf, process::Command};

fn main() {
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    for (name, entry, file) in [
        ("encode", "main", "encode.spv"),
        ("decode", "main", "decode.spv"),
        ("decode", "summarize", "summarize.spv"),
    ] {
        let source = format!("src/{name}.slang");
        println!("cargo:rerun-if-changed={source}");
        let status = Command::new("slangc")
            .args([
                "-target", "spirv", "-stage", "compute", "-entry", entry, "-o",
            ])
            .arg(output.join(file))
            .arg(&source)
            .status()
            .expect("install Slang and put slangc on PATH to compile Axial video shaders");
        assert!(
            status.success(),
            "slangc failed to compile {source} ({entry})"
        );
    }
}
