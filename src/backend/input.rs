use smithay::{
    backend::{
        libinput::{LibinputInputBackend, LibinputSessionInterface},
        session::{Session, libseat::LibSeatSession},
    },
    reexports::input::Libinput,
};

pub fn create(session: LibSeatSession) -> Result<Libinput, Box<dyn std::error::Error>> {
    let seat = session.seat();
    let mut input =
        Libinput::new_with_udev::<LibinputSessionInterface<LibSeatSession>>(session.into());
    input
        .udev_assign_seat(&seat)
        .map_err(|_| std::io::Error::other("libinput could not assign the seat"))?;
    Ok(input)
}

pub fn backend(input: Libinput) -> LibinputInputBackend {
    LibinputInputBackend::new(input)
}
