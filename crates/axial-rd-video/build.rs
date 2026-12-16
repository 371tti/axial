use naga::{
    back::spv,
    valid::{Capabilities, ValidationFlags, Validator},
};
use std::{env, fs, path::PathBuf};
fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    for name in ["encode", "decode"] {
        let path = format!("src/{name}.wgsl");
        println!("cargo:rerun-if-changed={path}");
        let source = fs::read_to_string(path).unwrap();
        let module = naga::front::wgsl::parse_str(&source)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&source)));
        let info = Validator::new(ValidationFlags::all(), Capabilities::PUSH_CONSTANT)
            .validate(&module)
            .unwrap();
        let words = spv::write_vec(&module, &info, &spv::Options::default(), None).unwrap();
        fs::write(
            out.join(format!("{name}.spv")),
            words
                .into_iter()
                .flat_map(u32::to_le_bytes)
                .collect::<Vec<_>>(),
        )
        .unwrap();
    }
}
