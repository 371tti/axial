use axial_wm::AxialWm;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    axial_core::run(AxialWm::new())
}
