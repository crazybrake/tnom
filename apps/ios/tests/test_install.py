"""Check the local device and install-only contract without a phone."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


class PhoneInstaller(unittest.TestCase):
    def run_installer(self, arguments=(), device=True, app=True,
                      signature=True, newer=False):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            shutil.copy(Path(__file__).parents[1] / 'install.sh', root)
            if device:
                (root / 'Device.local').write_text('configured-device\n')
            if app:
                product = root / 'build/signed/Build/Products'
                signed = product / 'Debug-iphoneos/Im.app'
                signed.mkdir(parents=True)
                executable = signed / 'Im'
                executable.write_bytes(b'fixture')
                if newer:
                    unsigned = root / 'build/device/Build/Products'
                    unsigned = unsigned / 'Debug-iphoneos/Im.app/Im'
                    unsigned.parent.mkdir(parents=True)
                    unsigned.write_bytes(b'new fixture')
                    stamp = executable.stat().st_mtime_ns + 1_000_000
                    os.utime(unsigned, ns=(stamp, stamp))
            binary = root / 'bin'
            binary.mkdir()
            for name in ['xcodebuild', 'codesign', 'xcrun']:
                script = binary / name
                script.write_text('''#!/usr/bin/env python3
import json, os, sys
from pathlib import Path
name = Path(sys.argv[0]).name
with open(os.environ['CALLS'], 'a') as out:
    out.write(json.dumps([name] + sys.argv[1:]) + '\\n')
if name == 'codesign' and os.environ['SIGNATURE'] == 'bad':
    raise SystemExit(1)
if '--json-output' in sys.argv:
    p = sys.argv[sys.argv.index('--json-output') + 1]
    Path(p).write_text(json.dumps({'result': {'identifier':
        'transport-device'}}))
''')
                script.chmod(0o755)
            env = dict(os.environ, PATH=f'{binary}:/usr/bin:/bin',
                       CALLS=str(root / 'calls'),
                       SIGNATURE='good' if signature else 'bad')
            result = subprocess.run(['bash', str(root / 'install.sh'),
                                     *arguments], env=env,
                                    capture_output=True, text=True)
            log = root / 'calls'
            calls = [json.loads(line) for line in log.read_text()
                     .splitlines()] if log.exists() else []
            return result, calls

    def test_private_target_install_skips_build_and_launch(self):
        result, calls = self.run_installer(['--install-only'])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertFalse(any(c[0] == 'xcodebuild' for c in calls))
        self.assertFalse(any('launch' in c for c in calls))
        details = next(c for c in calls if 'details' in c)
        self.assertIn('configured-device', details)
        install = next(c for c in calls if 'install' in c)
        self.assertIn('transport-device', install)

    def test_explicit_device_overrides_private_default(self):
        result, calls = self.run_installer(
            ['--install-only', 'explicit-device'])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('explicit-device',
                      next(c for c in calls if 'details' in c))

    def test_missing_target_app_or_signature_prevents_install(self):
        for options in [{'device': False}, {'app': False},
                        {'signature': False}]:
            with self.subTest(options=options):
                result, calls = self.run_installer(
                    ['--install-only'], **options)
                self.assertNotEqual(result.returncode, 0)
                self.assertFalse(any('install' in c for c in calls))

    def test_prepare_only_signs_without_install_or_launch(self):
        result, calls = self.run_installer(['--prepare-only'])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue(any(c[0] == 'xcodebuild' for c in calls))
        self.assertFalse(any('install' in c or 'launch' in c
                             for c in calls))

    def test_newer_unsigned_build_is_not_silently_ignored(self):
        result, calls = self.run_installer(['--install-only'], newer=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('make ios-sign', result.stderr)
        self.assertFalse(any('install' in c for c in calls))


if __name__ == '__main__':
    unittest.main()
