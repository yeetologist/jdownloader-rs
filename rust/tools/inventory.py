import collections
import json
import pathlib
import re
import subprocess
import sys

root = pathlib.Path(__file__).resolve().parents[2]
plan = json.loads(pathlib.Path(sys.argv[1]).read_text())
units = plan['units']
packages = collections.defaultdict(set)
imports = collections.defaultdict(set)
for unit in units:
    for name in unit['files']:
        if not name.startswith('svn_'):
            raise ValueError(f'Non-reference source in analysis: {name}')
        text = (root / name).read_text(errors='replace')
        package = re.search(r'(?m)^\s*package\s+([\w.]+)\s*;', text)
        if package:
            packages[package[1]].add(unit['id'])
        imports[unit['id']].update(re.findall(r'(?m)^\s*import\s+(?:static\s+)?([\w.]+)\*?\s*;', text))

out = root / 'rust'
with (out / 'units.jsonl').open('w') as stream:
    for unit in sorted(units, key=lambda item: item['id']):
        dependencies = set()
        for target in imports[unit['id']]:
            while target and target not in packages:
                target = target.rpartition('.')[0]
            dependencies.update(packages.get(target, ()))
        dependencies.discard(unit['id'])
        row = {k: unit[k] for k in ('id', 'status', 'loc', 'bridgeable', 'parse_errors')}
        row['files'] = len(unit['files'])
        row['imports'] = sorted(dependencies)
        print(json.dumps(row, separators=(',', ':')), file=stream)

tracked = subprocess.check_output(['git', 'ls-files', 'svn_*/*.java'], cwd=root, text=True).splitlines()
missing = set(tracked).difference(name for unit in units for name in unit['files'])
(out / 'outside-analysis.txt').write_text(''.join(name + '\n' for name in sorted(missing)))
print(plan['summary'], 'outside source units:', len(missing))
