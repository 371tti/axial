use std::{env, path::PathBuf, process::Command};

fn main() {
    let source = "src/shader.slang";
    println!("cargo:rerun-if-changed={source}");
    let output =
        PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR for build scripts"));

    for (entry, stage, file, define) in [
        ("vertexMain", "vertex", "vertex.spv", None),
        ("fragmentMain", "fragment", "fragment.spv", None),
        ("fragmentMain", "fragment", "blur.spv", Some("-DAXIAL_BLUR")),
        ("fragmentMain", "fragment", "fade.spv", Some("-DAXIAL_FADE")),
        ("fragmentMain", "fragment", "grid.spv", Some("-DAXIAL_GRID")),
    ] {
        let mut command = Command::new("slangc");
        command.args(define);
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
