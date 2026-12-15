fn main() {
    if let Err(error) = axial_wmc_ui::run() {
        eprintln!("axial-wmc-ui: {error}");
        std::process::exit(1);
    }
}
