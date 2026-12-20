"""A real Wayland client. Report GTK's events independently of Axial's replies."""

import json
import os
from pathlib import Path

import gi
gi.require_version("Gtk", "4.0")
from gi.repository import Gtk, GLib


log = (Path(os.environ["XDG_RUNTIME_DIR"]) / "events").open("w")


def record(*event):
    print(json.dumps(event), file=log, flush=True)


def window(name, child):
    win = Gtk.Window(title=name, decorated=False)
    win.set_child(child)
    win.present()
    return win


button = Gtk.Button(label="Click")
button.connect("clicked", lambda *_: record("click"))
motion = Gtk.EventControllerMotion()
motion.connect("motion", lambda _, x, y: record("motion", x, y))
button.add_controller(motion)
gesture = Gtk.GestureClick()
gesture.set_propagation_phase(Gtk.PropagationPhase.CAPTURE)
gesture.connect("pressed", lambda _, n, x, y: record("press", x, y))
gesture.connect("released", lambda _, n, x, y: record("release", x, y))
button.add_controller(gesture)
target = window("Button", button)
editor = window("Other", Gtk.Label(label="Other"))
GLib.MainLoop().run()
