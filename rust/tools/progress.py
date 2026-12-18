import argparse
import json
import posixpath
from collections import defaultdict
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
NOTES = '## Reproducing the report\n'


def rows(path):
    with path.open(encoding='utf-8') as stream:
        for number, line in enumerate(stream, 1):
            if line.strip():
                try:
                    yield json.loads(line)
                except ValueError as error:
                    raise ValueError(f'{path}:{number}: {error}') from error


def audit_status(path, manifest, recorded):
    if not path.exists():
        return 'missing'
    latest = None
    for row in rows(path):
        if row.get('command') == 'gate':
            latest = row
    if latest is None:
        return 'no gate'
    if latest.get('crate') != manifest['crate_name'] or latest.get('unit') != manifest['unit']:
        return 'identity mismatch'
    gate = latest.get('gate') or {}
    if gate.get('passed') is not True:
        return 'not passed'
    checks = gate.get('checks', 0)
    if type(checks) is not int or checks <= 0 or gate.get('checks_passed') != checks:
        return 'incomplete checks'
    cases = latest.get('cases') or {}
    if not recorded or cases.get('matched') != recorded or cases.get('total') != recorded:
        return 'case mismatch'
    return 'passed'


def read_port(root, path):
    manifest = json.loads(path.read_text(encoding='utf-8'))
    port = path.parent.name
    source = posixpath.normpath(posixpath.join('rust/ports', port, manifest['root'], manifest['unit']))
    if not source.startswith('svn_') or not source.endswith('.java'):
        raise ValueError(f'{path}: unexpected source {source}')
    package, _, file = source.rpartition('/')
    names = [item['name'] for item in manifest['exports']]
    overloaded = sorted(item['name'] for item in manifest['js_only']
                        if 'overload' in item['reason'].lower())
    seen = set()
    recorded = 0
    cases = path.with_name('cases.jsonl')
    if cases.exists():
        for case in rows(cases):
            recorded += 1
            seen.add(case['fn'])
    audit = audit_status(root / 'evidence' / f'{port}-audit.jsonl', manifest, recorded)
    gaps = [item['name'] + ': ' + item['reason'] for item in manifest['js_only']
            if item['name'] not in overloaded]
    if overloaded:
        gaps.append('Overloads retained in Java: ' + ', '.join(overloaded))
    if len(set(names)) != len(names):
        gaps.append('ambiguous overloaded exports')
    if not names or seen != set(names):
        gaps.append('recorded functions differ from exports or no exports')
    if manifest.get('classes'):
        gaps.append('class coverage not assessed')
    if manifest.get('messages') is not True:
        gaps.append('exception messages not checked')
    return dict(port=port, package=package + '/', file=file, exports=len(names),
                recorded=recorded, audit=audit, overloaded=overloaded, gaps=gaps)


def report(root):
    units = {}
    for unit in rows(root / 'units.jsonl'):
        if unit['id'] in units:
            raise ValueError(f"duplicate analyzer unit: {unit['id']}")
        units[unit['id']] = unit
    groups = defaultdict(list)
    ports = []
    for path in sorted((root / 'ports').glob('*/rust-anything.json')):
        port = read_port(root, path)
        package = port['package']
        if package not in units:
            raise ValueError(f'{path}: no analyzer unit for {package}')
        if any(other['file'] == port['file'] for other in groups[package]):
            raise ValueError(f"duplicate source: {package}{port['file']}")
        groups[package].append(port)
        ports.append(port)
    packages = []
    for package, members in sorted(groups.items()):
        unit = units[package]
        complete_files = sum(p['audit'] == 'passed' and not p['gaps'] for p in members)
        exports = sum(p['exports'] for p in members)
        complete = (complete_files == len(members) == unit['files']
                    and exports == unit['bridgeable'] and unit['parse_errors'] == 0)
        packages.append(dict(package=package, complete=complete, files=unit['files'],
                             complete_files=complete_files, exports=exports,
                             bridgeable=unit['bridgeable'], parse_errors=unit['parse_errors']))
    passed = [p for p in ports if p['audit'] == 'passed']
    return dict(units=len(units), files=sum(u['files'] for u in units.values()),
                complete=sum(p['complete'] for p in packages),
                partial=sum(not p['complete'] for p in packages),
                recorded=sum(p['recorded'] for p in ports), passed_ports=len(passed),
                matched=sum(p['recorded'] for p in passed), packages=packages, ports=ports)


def markdown(data):
    lines = [
        '# Java bridge progress', '',
        f"**{data['complete']} of {data['units']} analyzer packages complete** "
        f"({data['files']} source files in inventory). "
        f"Additional packages with partial or unaudited ports: {data['partial']}.", '',
        f"{data['passed_ports']} of {len(data['ports'])} ports have passing gate audits. "
        f"{data['recorded']} cases recorded; {data['matched']} matched in passing audits.", '',
        '| Analyzer package | Complete files | Exports / bridgeable | Parse errors | Status |',
        '| --- | ---: | ---: | ---: | --- |',
    ]
    for p in data['packages']:
        status = 'complete' if p['complete'] else 'partial'
        lines.append(f"| `{p['package']}` | {p['complete_files']}/{p['files']} | "
                     f"{p['exports']}/{p['bridgeable']} | {p['parse_errors']} | {status} |")
    lines.extend(['', '| Port | Source | Exports | Recorded | Gate audit | Coverage gaps |',
                  '| --- | --- | ---: | ---: | --- | --- |'])
    for p in data['ports']:
        gaps = '; '.join(p['gaps']).replace('|', r'\|') or '—'
        lines.append(f"| [{p['port']}](ports/{p['port']}/rust-anything.json) | `{p['file']}` | "
                     f"{p['exports']} | {p['recorded']} | {p['audit']} | {gaps} |")
    return '\n'.join(lines) + '\n\n'


def main():
    parser = argparse.ArgumentParser(description='Report archived Java bridge progress.')
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--json', action='store_true', help='print machine-readable counts')
    mode.add_argument('--write', action='store_true', help='refresh tables in PROGRESS.md')
    mode.add_argument('--check', action='store_true', help='fail if PROGRESS.md is stale')
    args = parser.parse_args()
    data = report(ROOT)
    if args.json:
        print(json.dumps(data, indent=2, sort_keys=True))
        return
    summary = markdown(data)
    if not (args.write or args.check):
        print(summary, end='')
        return
    path = ROOT / 'PROGRESS.md'
    current = path.read_text(encoding='utf-8')
    _, marker, notes = current.partition(NOTES)
    if not marker:
        parser.error(f'missing {NOTES.strip()} in {path}')
    updated = summary + marker + notes
    if args.write:
        path.write_text(updated, encoding='utf-8')
    elif updated != current:
        parser.error('stale PROGRESS.md; rerun with --write')


if __name__ == '__main__':
    main()
