"""Send keys only after the real terminal has displayed the requested prompt."""

import os
import sys

import pexpect

expected, command, *args = sys.argv[1:]
separator = args.index("--")
steps = iter(args[separator + 1 :])
with pexpect.spawn(
    command,
    args[:separator],
    env={**os.environ, "TERM": "xterm-256color", "NO_COLOR": "1"},
    dimensions=(24, 160),
    encoding="utf-8",
    timeout=15,
) as child:
    child.logfile_read = sys.stdout
    for prompt, keys in zip(steps, steps, strict=True):
        child.expect_exact(prompt)
        child.send(keys)
    child.expect(pexpect.EOF)

if child.exitstatus != int(expected):
    sys.exit(f"Expected exit {expected}, got {child.exitstatus} (signal {child.signalstatus})")
