use smithay::{delegate_output, wayland::output::OutputHandler};

use crate::state::App;

impl OutputHandler for App {}
delegate_output!(App);
