use std::{env, path::PathBuf, process::Command};

fn main() {
    let source = "src/shader.slang";
    println!("cargo:rerun-if-changed={source}");
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap());

    for (entry, stage, file, pulse) in [
        ("vertexMain", "vertex", "vertex.spv", false),
        ("fragmentMain", "fragment", "fragment.spv", false),
        ("fragmentMain", "fragment", "pulse.spv", true),
    ] {
        let mut command = Command::new("slangc");
        if pulse {
            command.arg("-DAXIAL_PULSE");
        }
        command.args([
            "-target",
            "spirv",
            "-fvk-use-entrypoint-name",
            "-stage",
            stage,
            "-entry",
            entry,
            "-o",
        ]);
        let status = command
            .arg(output.join(file))
            .arg(source)
            .status()
            .expect("slangc is required to compile axial-renderer shaders");
        assert!(status.success(), "slangc failed to compile {entry}");
    }
}
