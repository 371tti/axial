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
entry = Gtk.Entry()
entry.connect("changed", lambda widget: record("text", widget.get_text()))
editor = window("Other", entry)
entry.grab_focus()
keys = Gtk.EventControllerKey()
keys.set_propagation_phase(Gtk.PropagationPhase.CAPTURE)
keys.connect("key-pressed", lambda _, k, code, state: record("down", k, code))
keys.connect("key-released", lambda _, k, code, state: record("up", k, code))
editor.add_controller(keys)
GLib.MainLoop().run()
