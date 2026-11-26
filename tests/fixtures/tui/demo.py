#!/usr/bin/env python3
"""Curses TUI fixture: draws a title and a 3-row table, quits on "q"."""

from __future__ import annotations

import curses
import sys
import time


def _draw(stdscr: "curses.window") -> None:
    stdscr.addstr(0, 0, "demo table")
    for row, label in enumerate(("alpha", "beta", "gamma"), start=2):
        stdscr.addstr(row, 0, label)
    stdscr.addstr(6, 0, "press q to quit")
    stdscr.refresh()
    while True:
        if stdscr.getch() == ord("q"):
            return


def main(argv: list[str]) -> int:
    flags = argv[1:]
    if "--wide" in flags:
        sys.stdout.write("\x1b[1;1H" + "x" * 90)
        sys.stdout.flush()
        sys.stdin.read(1)
        return 0
    if "--stuck" in flags:
        time.sleep(10)
        return 0
    curses.wrapper(_draw)
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
