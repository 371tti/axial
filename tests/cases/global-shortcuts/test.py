"""Exercise the public portal and the same seat pool that RD and MCP use."""

import os
from pathlib import Path
from unittest import SkipTest


def test(axial):
    try:
        from gi.repository import Gio, GLib
    except ImportError as error:
        raise SkipTest(str(error)) from error

    app = "org.example.Keys"
    desktop = Path(os.environ["XDG_DATA_HOME"]) / "applications" / f"{app}.desktop"
    desktop.parent.mkdir(parents=True, exist_ok=True)
    desktop.write_text("[Desktop Entry]\nType=Application\nName=Shortcuts test\nExec=python3\n")
    bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    service = "org.freedesktop.portal.Desktop"
    root = "/org/freedesktop/portal/desktop"
    portal = "org.freedesktop.portal."
    shortcuts = portal + "GlobalShortcuts"
    events = []

    def call(method, signature, args, interface=shortcuts, path=root, dest=service):
        result = bus.call_sync(dest, path, interface, method, GLib.Variant(signature, args),
                               None, Gio.DBusCallFlags.NONE, 5000, None)
        return result.unpack()

    def received(connection, sender, path, interface, signal, args):
        if interface in (shortcuts, portal + "Request"):
            events.append((signal, args.unpack()))

    def wait(name):
        def ready():
            while GLib.MainContext.default().iteration(False):
                pass
            return events
        axial.wait_until(ready)
        signal, data = events.pop(0)
        assert signal == name, (signal, data)
        return data

    def request(method, signature, args):
        call(method, signature, args)
        code, result = wait("Response")
        assert code == 0, (method, code, result)
        return result

    try:
        call("Register", "(sa{sv})", (app, {}), "org.freedesktop.host.portal.Registry")
    except GLib.Error as error:
        if Gio.DBusError.get_remote_error(error) in (
            "org.freedesktop.DBus.Error.ServiceUnknown", "org.freedesktop.DBus.Error.UnknownMethod",
        ):
            raise SkipTest("xdg-desktop-portal with host Registry required") from error
        raise
    bus.signal_subscribe(service, None, None, None, None, Gio.DBusSignalFlags.NONE, received)
    # Knowing a valid app ID and speaking to the backend directly must not suffice.
    try:
        call("CreateSession", "(oosa{sv})", ("/request", "/session", app, {}),
             "org.freedesktop.impl.portal.GlobalShortcuts", root, "org.freedesktop.impl.portal.desktop.axial")
    except GLib.Error as error:
        assert Gio.DBusError.get_remote_error(error) == "org.freedesktop.DBus.Error.AccessDenied"
    else:
        raise AssertionError("backend accepted a caller-supplied app ID")

    handle = request("CreateSession", "(a{sv})", ({"session_handle_token": GLib.Variant("s", "talk")},))["session_handle"]
    saved = request("ListShortcuts", "(oa{sv})", (handle, {}))
    actions = [("talk", {"description": GLib.Variant("s", "Push to talk"),
                         "preferred_trigger": GLib.Variant("s", "F9")})]
    assert request("BindShortcuts", "(oa(sa{sv})sa{sv})", (handle, actions, "", {})) == saved
    assert saved["shortcuts"][0][1]["trigger_description"] == "Ctrl+Shift+F8"

    def chord(seat, down):
        # Let go of a modifier first. Deactivation belongs to the original trigger.
        for code in ([29, 42, 66] if down else [42, 66, 29]):
            seat.command(f"key {code} {'down' if down else 'up'}")

    local, pool = axial.seat("seat0"), axial.seat("pool")
    chord(local, True)
    assert wait("Activated")[:2] == (handle, "talk")
    chord(local, False)
    assert wait("Deactivated")[:2] == (handle, "talk")
    slot = pool.command("claim Alice")
    pool.command("attach other")
    chord(pool, True)
    assert wait("Activated")[:2] == (handle, "talk")
    chord(local, True)
    chord(local, False)
    # No second activation, and no release until the last owner disconnects.
    pool.stream.close()
    pool.sock.close()
    del axial.seats["pool"]
    assert wait("Deactivated")[:2] == (handle, "talk")
    next_seat = axial.seat("pool")
    assert next_seat.command("claim Bob") == slot
    next_seat.command("attach other")
    chord(next_seat, True)
    chord(next_seat, False)
    # Revoke while the application is still running. Any leaked input would
    # precede the change signal on the same bus connection.
    axial.config.write_text(axial.config.read_text().split("shortcuts:")[0])
    assert wait("ShortcutsChanged") == (handle, [])
    chord(local, True)
    chord(local, False)
    assert request("ListShortcuts", "(oa{sv})", (handle, {})) == {"shortcuts": []}
    # v2 configuration and a second bind request can overlap. Closing
    # the first session should advance the queue without approving either.
    other = axial.seat("other")
    call("ConfigureShortcuts", "(osa{sv})", (handle, "", {}))
    first = axial.wait_until(lambda: other.windows()["windows"])[0]["id"]
    second = request("CreateSession", "(a{sv})", ({"session_handle_token": GLib.Variant("s", "second")},))["session_handle"]
    pending, = call("BindShortcuts", "(oa(sa{sv})sa{sv})", (second, actions, "", {}))
    assert [w["id"] for w in other.windows()["windows"]] == [first]
    call("Close", "()", (), portal + "Session", handle)
    axial.wait_until(lambda: [w for w in other.windows()["windows"] if w["id"] != first])
    call("Close", "()", (), portal + "Request", pending)
    axial.wait_until(lambda: not other.windows()["windows"])
    assert "shortcuts:" not in axial.config.read_text()
