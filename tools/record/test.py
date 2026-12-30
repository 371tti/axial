"""Scenario entry point for tools/headless.py."""

import os
from time import sleep

TERMINAL = ["alacritty", "-o", "font.size=19", "-o", 'font.normal.family="Adwaita Mono"',
            "-o", "window.padding.x=32", "-o", "window.padding.y=28",
            "-o", 'colors.primary.background="#151722"', "-o", 'colors.primary.foreground="#dce6f6"']
EDITOR = ["vim", "-Nu", "NONE", "-n", "-c", "set number laststatus=2 noswapfile cursorline",
          "-c", "syntax on", "-c", "colorscheme habamax", "-c", "hi Normal guibg=NONE ctermbg=NONE",
          "-c", "hi Comment ctermfg=110 | hi yamlBlockMappingKey ctermfg=117 | hi LineNr ctermfg=60 | hi StatusLine cterm=bold ctermbg=24 ctermfg=195"]


def test(a):
    seat, desk = a.seat("seat0"), a.seat("Desk")

    def launch(*args, **kwargs):
        count = len(desk.windows()["windows"])
        a.launch(*args, **kwargs)
        a.wait_until(lambda: len(desk.windows()["windows"]) > count, timeout=12)
        sleep(.4)

    scene = os.environ["SCENE"]
    if scene in ("mcp", "live"):
        from actors import film
        desk.command("view -4800 0")
        seat.command("move 1919 1079")
        launch(*TERMINAL, "-e", *EDITOR, "config.yaml", cwd=a.runtime)
        launch(*TERMINAL, "-o", 'colors.primary.background="#101f28"', "-e",
               "script", "-qefc", "bash --noprofile --norc -i", "terminal.log", cwd=a.runtime,
               env={**os.environ, "PS1": r"\[\e[1;96m\]axial \[\e[1;92m\]❯ \[\e[0m\]"})
        desk.command("detach")
        film(a, seat, scene == "live")
    else:
        a.config.write_bytes((a.runtime / "home/Projects/config.yaml").read_bytes())
        sleep(.3)
        from controls import film
        film(a, seat, desk, launch, TERMINAL, EDITOR, scene)
