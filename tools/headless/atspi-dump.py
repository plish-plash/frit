"""Prints the AT-SPI tree of every application on the accessibility bus: role, name, value and main states.

Run by atspi.sh, inside its private D-Bus session. Uses only `gdbus`, so it needs no Python packages.

With DO_ACTION=NAME, it also performs the first action of the first non-label node named NAME (a click, for a button),
as a screen reader would, and prints the tree again afterwards.
"""

import os
import re
import subprocess
import time

ROLES = {7: "check box", 11: "combo box", 23: "frame", 29: "label", 33: "menu", 35: "menu item", 37: "page tab",
         38: "page tab list", 39: "panel", 40: "password text", 41: "popup menu", 43: "button", 44: "radio button", 48: "scroll bar",
         49: "scroll pane", 51: "slider", 62: "toggle button", 69: "window", 75: "application", 79: "entry"}
STATES = {4: "checked", 10: "expanded", 12: "focused", 20: "pressed", 23: "selected"}
CHILD = r"\('([^']*)', (?:objectpath )?'([^']*)'\)"


def call(*args):
    return subprocess.run(["gdbus", "call", *args], capture_output=True, text=True).stdout.strip()


ADDRESS = re.search(r"'([^']*)'", call("--session", "--dest", "org.a11y.Bus", "--object-path", "/org/a11y/bus",
                                        "--method", "org.a11y.Bus.GetAddress")).group(1)


def method(dest, path, name, *args):
    return call("--address", ADDRESS, "--dest", dest, "--object-path", path, "--method", name, *args)


def prop(dest, path, interface, name):
    return method(dest, path, "org.freedesktop.DBus.Properties.Get", interface, name)


def dump(dest, path, depth, action):
    role = re.search(r"uint32 (\d+)", method(dest, path, "org.a11y.atspi.Accessible.GetRole"))
    role = ROLES.get(int(role.group(1)), role.group(1)) if role else "?"
    # gdbus quotes a string that has an apostrophe in it with double quotes.
    name = re.search(r"""<(['"])(.*)\1>""", prop(dest, path, "org.a11y.atspi.Accessible", "Name"))
    name = name.group(2) if name else ""
    words = re.findall(r"(?:uint32 )?(\d+)(?=[,\]])", method(dest, path, "org.a11y.atspi.Accessible.GetState"))
    bits = int(words[0]) if words else 0
    states = [state for bit, state in STATES.items() if bits & (1 << bit)]
    value = re.search(r"<([\d.]+)>", prop(dest, path, "org.a11y.atspi.Value", "CurrentValue"))
    line = f"{role} {name!r}" if name else role
    if value:
        line += f" = {value.group(1)}"
    if states:
        line += f" [{', '.join(states)}]"
    if role in ("entry", "password text"):
        # What screen readers read through the Text interface, with the caret.
        # gdbus would read a bare -1 as an option.
        text = re.search(r"\('(.*)',\)", method(dest, path, "org.a11y.atspi.Text.GetText", "int32 0", "int32 -1"))
        caret = re.search(r"<(-?\d+)>", prop(dest, path, "org.a11y.atspi.Text", "CaretOffset"))
        line += f" text={text.group(1) if text else '?'!r} caret={caret.group(1) if caret else '?'}"
    print("  " * depth + line)
    if action.get("name") == name and role != "label":
        print("  " * depth + "-> DoAction(0): " + method(dest, path, "org.a11y.atspi.Action.DoAction", "0"))
        action.clear()
    for child in re.findall(CHILD, method(dest, path, "org.a11y.atspi.Accessible.GetChildren")):
        dump(*child, depth + 1, action)


apps = method("org.a11y.atspi.Registry", "/org/a11y/atspi/accessible/root", "org.a11y.atspi.Accessible.GetChildren")
for app in re.findall(CHILD, apps):
    action = {"name": os.environ["DO_ACTION"]} if os.environ.get("DO_ACTION") else {}
    dump(*app, 0, action)
    if os.environ.get("DO_ACTION"):
        time.sleep(0.5)
        print("-- after the action:")
        dump(*app, 0, {})
