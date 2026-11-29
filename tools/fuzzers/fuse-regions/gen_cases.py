"""One ATMISP `Load` case per AS family (no input JEDEC file: in SVF mode Load writes the blank
image, whose NOTE comments label every fuse region; see regions.py).

  python3 tools/fuzzers/fuse-regions/gen_cases.py cases.json
"""
import json, sys
import os
# the output file's directory (a fresh checkout has no .scratch/ yet)
if len(sys.argv) > 1 and not sys.argv[1].startswith('-'):
    os.makedirs(os.path.dirname(os.path.abspath(sys.argv[1])), exist_ok=True)

json.dump([dict(name='rg_%s' % d, devices=[dict(name=d, instr=5, jed='a.jed')], jeds={})
           for d in ('ATF1502AS', 'ATF1504AS', 'ATF1508AS')], open(sys.argv[1], 'w'))
