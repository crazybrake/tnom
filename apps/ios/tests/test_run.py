"""Check that the launcher opens the app it actually installed."""
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import tempfile
import unittest


class SimulatorLauncher(unittest.TestCase):
    def test_launches_the_built_bundle_and_replaces_its_process(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            shutil.copy(Path(__file__).parents[1] / 'run.sh', root)
            app = root / 'build/simulator/Build/Products'
            app = app / 'Debug-iphonesimulator/Im.app'
            app.mkdir(parents=True)
            with (app / 'Info.plist').open('wb') as file:
                plistlib.dump({'CFBundleIdentifier': 'test.fixture'}, file)
            binary = root / 'bin'
            binary.mkdir()
            log = root / 'calls'
            for name, script in {
                'xcrun': '#!/bin/sh\nprintf "%s\\n" "$*" >> "$CALLS"\n',
                'open': '#!/bin/sh\nexit 0\n',
                'xcode-select': '#!/bin/sh\necho /no/test/xcode\n',
            }.items():
                path = binary / name
                path.write_text(script)
                path.chmod(0o755)
            env = dict(os.environ, PATH=f'{binary}:/usr/bin:/bin',
                       CALLS=str(log))
            subprocess.run(['bash', str(root / 'run.sh'), 'test-device'],
                           env=env, check=True)
            calls = log.read_text().splitlines()
            self.assertEqual(calls, [
                f'simctl install test-device {app}',
                'simctl launch --terminate-running-process '
                'test-device test.fixture',
            ])


if __name__ == '__main__':
    unittest.main()
