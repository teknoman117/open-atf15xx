#!/usr/bin/env python3
"""Pin constraints from a fit: the pins a build chose, as `set_io` lines.

    tools/flow/pins_to_acf.py OUT/TOP.pins.json [--outputs | --inputs] [BASE.acf] > TOP.acf

Reads the `.pins.json` that `atf15xx-tool build` writes and prints a constraints file that
binds every port bit to its pin (after the lines of BASE.acf, if given). `--outputs` /
`--inputs`: only those. Ports the fit gave no pin are left out. For keeping a board's pinout
across rebuilds, and for measuring what bound pins do to the fitter (log 05, 2026-12-02).
"""
import json, sys

args = [a for a in sys.argv[1:] if not a.startswith('--')]
if not args:
    sys.exit(__doc__)
ports = json.load(open(args[0]))['ports']
want = lambda e: ('--outputs' not in sys.argv or e['dir'] != 'input') and ('--inputs' not in sys.argv or e['dir'] == 'input')
if len(args) > 1:
    sys.stdout.write(open(args[1]).read())
for name, e in sorted(ports.items()):
    if e['pin'] is not None and want(e):
        print('set_io %s %d' % (name, e['pin']))
