#!/usr/bin/env python3
"""GTK controller and live preview for Axial's local viewport socket."""

import argparse
import os
from pathlib import Path
import queue
import socket
import threading

import gi
gi.require_version("Gtk", "4.0")
gi.require_version("Gdk", "4.0")
from gi.repository import Gdk, Gio, GLib, Gtk


class Controller(Gtk.ApplicationWindow):
    def __init__(self, app, path, claim):
        super().__init__(application=app, title="Axial Viewport")
        self.requests, self.replies = queue.Queue(), queue.Queue()
        self.closed = False
        self.current = self.attached = ""
        self.in_flight = False
        self.motion = None
        self.held = set()
        self.set_default_size(960, 620)
        self.width, self.height = 1, 1
        self.image = Gtk.Picture()
        self.image.set_content_fit(Gtk.ContentFit.CONTAIN)
        self.image.set_can_shrink(True)
        self.image.set_hexpand(True)
        self.image.set_vexpand(True)
        self.image.set_focusable(True)

        outer = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
        self.set_child(outer)
        row = Gtk.Box(spacing=4)
        outer.append(row)
        self.name = Gtk.Entry(placeholder_text="Viewport name", hexpand=True)
        row.append(self.name)
        for label, callback in (("List", self.list_views), ("Select", self.select),
                                ("Create", self.create), ("Attach", self.attach),
                                ("Detach", self.detach), ("Destroy", self.destroy)):
            button = Gtk.Button(label=label)
            button.connect("clicked", lambda _b, cb=callback: cb())
            row.append(button)
        row = Gtk.Box(spacing=4)
        outer.append(row)
        self.camera = [Gtk.Entry(text=text, width_chars=6) for text in ("0", "0")]
        for label, entry in zip(("Camera X", "Y"), self.camera):
            row.append(Gtk.Label(label=label))
            row.append(entry)
        button = Gtk.Button(label="Set camera")
        button.connect("clicked", lambda _b: self.set_camera())
        row.append(button)
        outer.append(self.image)
        self.status = Gtk.Label(xalign=0, wrap=True)
        outer.append(self.status)

        motion = Gtk.EventControllerMotion()
        motion.connect("motion", self.pointer)
        self.image.add_controller(motion)
        for button_no, evdev in ((1, 272), (3, 273)):
            gesture = Gtk.GestureClick(button=button_no)
            gesture.connect("pressed", lambda g, _n, x, y, code=evdev: self.button(g, x, y, code, "down"))
            gesture.connect("released", lambda g, _n, x, y, code=evdev: self.button(g, x, y, code, "up"))
            self.image.add_controller(gesture)
        scroll = Gtk.EventControllerScroll(flags=Gtk.EventControllerScrollFlags.VERTICAL)
        scroll.connect("scroll", self.scroll)
        self.image.add_controller(scroll)
        keys = Gtk.EventControllerKey()
        keys.connect("key-pressed", self.key_down)
        keys.connect("key-released", self.key_up)
        self.image.add_controller(keys)

        threading.Thread(target=self.io_loop, args=(path, claim), daemon=True).start()
        self.send("list")
        GLib.timeout_add(25, self.poll)
        GLib.timeout_add(150, self.capture)
        self.connect("close-request", self.on_close)
        self.image.connect("notify::has-focus", lambda w, _: self.release() if not w.has_focus() else None)

    def io_loop(self, path, claim):
        try:
            with socket.socket(socket.AF_UNIX) as sock:
                sock.settimeout(10)
                sock.connect(os.fspath(path))
                with sock.makefile("rb") as stream:
                    if claim is not None:
                        if not claim or any(c.isspace() for c in claim):
                            raise ValueError("Expected a single Seat name")
                        sock.sendall(f"claim {claim}\n".encode())
                        reply = stream.readline().decode().strip()
                        if not reply.startswith("OK "):
                            raise RuntimeError(reply or "Seat pool unavailable")
                    self.exchange(sock, stream)
        except Exception as error:
            self.replies.put(("error", str(error)))

    def exchange(self, sock, stream):
        while not self.closed:
            command = self.requests.get()
            if command is None:
                return
            line = command.encode()
            if len(line) >= 256 or b"\n" in line:
                self.replies.put(("line", command, "ERR invalid command line"))
                continue
            sock.sendall(line + b"\n")
            reply = stream.readline().decode().strip()
            if not reply:
                raise ConnectionError("Viewport socket closed")
            if reply.startswith("BGRA8 "):
                _, w, h, _ = reply.split()
                w, h = int(w), int(h)
                data = stream.read(w * h * 4)
                if len(data) != w * h * 4:
                    raise ConnectionError("Incomplete viewport frame")
                self.replies.put(("frame", command, w, h, data))
            else:
                self.replies.put(("line", command, reply))

    def send(self, command):
        if self.closed:
            return
        if self.motion:
            self.requests.put(self.motion)
            self.motion = None
        if command:
            self.requests.put(command)

    def poll(self):
        self.send(None)  # Flush the most recent motion between button events.
        try:
            while True:
                item = self.replies.get_nowait()
                if item[0] == "frame":
                    self.in_flight = False
                    _, command, w, h, pixels = item
                    if command != f"capture {self.current}":
                        continue
                    self.width, self.height = w, h
                    texture = Gdk.MemoryTexture.new(
                        self.width, self.height, Gdk.MemoryFormat.B8G8R8A8,
                        GLib.Bytes.new(pixels), self.width * 4)
                    self.image.set_paintable(texture)
                elif item[0] == "error":
                    self.closed = True
                    self.status.set_text(item[1])
                    return GLib.SOURCE_REMOVE
                else:
                    _, command, reply = item
                    op, _, name = command.partition(" ")
                    if op == "capture":
                        self.in_flight = False
                        if name == self.current:
                            self.show_view("")
                        else:
                            continue
                    if not reply.startswith("OK"):
                        self.status.set_text(reply)
                    elif op == "list":
                        self.status.set_text("Available · " + reply[3:])
                    elif op in ("attach", "detach", "create", "destroy"):
                        if op in ("attach", "detach"):
                            self.attached = name
                        if op in ("create", "attach"):
                            self.show_view(name)
                        elif op == "destroy" and name == self.current:
                            self.show_view("")
                        self.status.set_text(f"{command} · OK")
        except queue.Empty:
            pass
        return GLib.SOURCE_CONTINUE

    def capture(self):
        if self.current and not self.in_flight:
            self.in_flight = True
            self.send(f"capture {self.current}")
        return not self.closed

    def show_view(self, name):
        self.release()
        self.current = name
        self.image.set_paintable(None)
        self.set_title(f"Axial Viewport · {name}" if name else "Axial Viewport")

    def list_views(self):
        self.send("list")

    def select(self):
        self.show_view(self.name.get_text().strip())
        self.status.set_text("Preview only" if self.current != self.attached else "Attached")

    def create(self):
        self.send("create " + self.name.get_text().strip())

    def attach(self):
        self.release()
        self.attached = ""
        self.send("attach " + self.name.get_text().strip())

    def detach(self):
        self.release()
        self.attached = ""
        self.send("detach")

    def destroy(self):
        name = self.name.get_text().strip()
        if name == self.attached:
            self.detach()
        self.send("destroy " + name)

    def interactive(self):
        return self.current and self.current == self.attached and self.image.get_paintable() is not None

    def set_camera(self):
        if self.interactive():
            self.send("view " + " ".join(entry.get_text() for entry in self.camera))

    def pointer(self, _controller, x, y):
        if not self.interactive():
            return False
        w, h = self.image.get_width(), self.image.get_height()
        scale = min(w / self.width, h / self.height)
        if not scale:
            return False
        x = (x - (w - self.width * scale) / 2) / scale
        y = (y - (h - self.height * scale) / 2) / scale
        if 0 <= x < self.width and 0 <= y < self.height:
            self.motion = f"move {int(x)} {int(y)}"
            return True
        return False

    def transition(self, key, down):
        if down and key not in self.held and self.interactive():
            self.held.add(key)
            self.send(key + " down")
        elif not down and key in self.held:
            self.held.remove(key)
            self.send(key + " up")

    def release(self):
        for key in tuple(self.held):
            self.transition(key, False)

    def button(self, gesture, x, y, code, state):
        self.image.grab_focus()
        inside = self.pointer(gesture, x, y)
        if inside or state == "up":
            self.transition(f"button {code}", state == "down")

    def scroll(self, _controller, _dx, dy):
        if self.interactive() and dy:
            self.send(f"scroll 0 {1 if dy > 0 else -1}")
            return True
        return False

    def key_down(self, _controller, _keyval, keycode, _state):
        # GDK Wayland delivers XKB keycodes. The socket expects evdev codes.
        self.transition(f"key {keycode - 8}", True)
        return bool(self.interactive())

    def key_up(self, _controller, _keyval, keycode, _state):
        self.transition(f"key {keycode - 8}", False)

    def on_close(self, *_args):
        self.closed = True
        self.requests.put(None)
        return False


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--socket", help="socket filename; defaults to axial-pool.sock")
    parser.add_argument("--claim", default="viewport-gui", help="pool client name")
    args = parser.parse_args()
    runtime = os.environ.get("XDG_RUNTIME_DIR")
    if not runtime: parser.error("XDG_RUNTIME_DIR is not set")
    path = Path(runtime) / (args.socket or "axial-pool.sock")
    app = Gtk.Application(application_id="org.axial.Viewport", flags=Gio.ApplicationFlags.NON_UNIQUE)
    app.connect("activate", lambda a: Controller(a, path, None if args.socket else args.claim).present())
    app.run([])


if __name__ == "__main__":
    main()
