import json
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

if __package__:
    from . import progress
else:
    import progress


def write_rows(path, *rows):
    path.write_text(''.join(json.dumps(row) + '\n' for row in rows), encoding='utf-8')


class ProgressTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name) / 'rust'
        (self.root / 'evidence').mkdir(parents=True)
        self.unit = dict(id='svn_sample/src/math/', files=1, bridgeable=1, parse_errors=0)
        self.manifest = dict(root='../../../svn_sample/src/math', unit='Math.java',
                             crate_name='math', exports=[dict(name='add')],
                             js_only=[], messages=True)
        self.audit = dict(command='gate', crate='math', unit='Math.java',
                          gate=dict(passed=True, checks=3, checks_passed=3),
                          cases=dict(total=2, matched=2))
        self.audit_path = self.root / 'evidence/math-audit.jsonl'

    def add_port(self, manifest):
        path = self.root / 'ports' / manifest['crate_name']
        path.mkdir(parents=True, exist_ok=True)
        write_rows(path / 'rust-anything.json', manifest)
        write_rows(path / 'cases.jsonl', dict(fn='add', args=[2, 3], ok=5),
                   dict(fn='add', args=[0, 0], ok=0))

    def report(self):
        write_rows(self.root / 'units.jsonl', self.unit,
                   dict(self.unit, id='svn_other/src/math/'))
        self.add_port(self.manifest)
        return progress.report(self.root)

    def test_recording_and_non_gate_commands_are_not_gates(self):
        for command in (None, 'record', 'diff'):
            with self.subTest(command=command):
                if command:
                    write_rows(self.audit_path, dict(self.audit, command=command))
                data = self.report()
                self.assertEqual(data['recorded'], 2)
                self.assertEqual(data['matched'], 0)
                self.assertEqual(data['passed_ports'], 0)
                self.assertEqual(data['complete'], 0)
                self.assertEqual(data['partial'], 1)

    def test_last_gate_wins_once(self):
        failed = dict(self.audit, gate=dict(passed=False))
        write_rows(self.audit_path, failed, self.audit, self.audit)
        data = self.report()
        self.assertEqual(data['matched'], 2)
        self.assertEqual(data['complete'], 1)
        self.assertEqual(data['units'], 2)
        self.assertEqual(data['partial'], 0)
        write_rows(self.audit_path, self.audit, failed)
        self.assertEqual(self.report()['complete'], 0)

    def test_mismatched_or_incomplete_audit(self):
        for change in (dict(unit='Other.java'), dict(crate='other'),
                       dict(cases=dict(total=2, matched=1)),
                       dict(cases=dict(total=1, matched=1)),
                       dict(gate=dict(passed=True, checks=3, checks_passed=2))):
            with self.subTest(change=change):
                write_rows(self.audit_path, dict(self.audit, **change))
                self.assertEqual(self.report()['passed_ports'], 0)

    def test_retained_overloads_block_completion_even_with_passing_audit(self):
        self.manifest['js_only'] = [dict(name='subtract', reason='overloaded: several signatures')]
        write_rows(self.audit_path, self.audit)
        data = self.report()
        self.assertEqual(data['matched'], 2)
        self.assertEqual(data['complete'], 0)
        self.assertEqual(data['ports'][0]['overloaded'], ['subtract'])
        self.assertIn('Overloads retained in Java: subtract', progress.markdown(data))

    def test_incomplete_inventory_or_surface(self):
        write_rows(self.audit_path, self.audit)
        for key in ('files', 'bridgeable', 'parse_errors'):
            with self.subTest(key=key):
                self.unit[key] += 1
                self.assertEqual(self.report()['complete'], 0)
                self.unit[key] -= 1
        self.unit['bridgeable'] = 2
        for name in ('add', 'unrecorded'):
            with self.subTest(name=name):
                self.manifest['exports'] = [dict(name='add'), dict(name=name)]
                self.assertEqual(self.report()['complete'], 0)

    def test_two_files_count_as_one_package(self):
        self.unit.update(files=2, bridgeable=2)
        self.add_port(dict(self.manifest, unit='Extra.java', crate_name='extra'))
        write_rows(self.audit_path, self.audit)
        self.assertEqual(self.report()['partial'], 1)
        write_rows(self.root / 'evidence/extra-audit.jsonl',
                   dict(self.audit, unit='Extra.java', crate='extra'))
        data = self.report()
        self.assertEqual(data['complete'], 1)
        self.assertEqual(data['passed_ports'], 2)
        self.assertEqual(data['matched'], 4)
        self.assertEqual(progress.markdown(data), progress.markdown(self.report()))

    def test_cli_preserves_notes_and_detects_a_new_audit(self):
        self.report()
        script = self.root / 'tools/progress.py'
        script.parent.mkdir()
        shutil.copyfile(progress.__file__, script)
        doc = self.root / 'PROGRESS.md'
        notes = progress.NOTES + 'Synthetic instructions.\n'
        doc.write_text(notes, encoding='utf-8')

        def run(flag):
            return subprocess.run([sys.executable, str(script), flag], cwd=self.root,
                                  capture_output=True, text=True)

        self.assertEqual(run('--write').returncode, 0)
        self.assertTrue(doc.read_text(encoding='utf-8').endswith(notes))
        self.assertEqual(run('--check').returncode, 0)
        write_rows(self.audit_path, self.audit)
        self.assertIn('stale PROGRESS.md', run('--check').stderr)
        self.assertEqual(json.loads(run('--json').stdout)['complete'], 1)

    def test_ambiguous_inventory_rejected(self):
        self.add_port(dict(self.manifest, crate_name='copy'))
        with self.assertRaisesRegex(ValueError, 'duplicate source'):
            self.report()
        self.manifest['root'] += '/nested'
        with self.assertRaisesRegex(ValueError, 'no analyzer unit'):
            self.report()


if __name__ == '__main__':
    unittest.main()
