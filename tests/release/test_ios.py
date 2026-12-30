import importlib.util
from pathlib import Path
import plistlib
import tempfile
import unittest

ROOT = Path(__file__).parents[2]


def load(name):
    spec = importlib.util.spec_from_file_location(name.replace('-', '_'), ROOT / f'scripts/{name}.py')
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class SimulatorTests(unittest.TestCase):
    def test_prefers_the_newest_runtime_and_ignores_older_systems(self):
        runtime = 'com.apple.CoreSimulator.SimRuntime.iOS-'
        devices = {
            runtime + '26-4': [{'name': 'iPhone 17', 'udid': 'old'}],
            runtime + '27-0': [{'name': 'iPhone 18', 'udid': 'first'}, {'name': 'iPad Pro', 'udid': 'pad'}],
            runtime + '27-2': [{'name': 'iPhone 18', 'udid': 'new'}],
            'com.apple.CoreSimulator.SimRuntime.watchOS-27-0': [{'name': 'iPhone?', 'udid': 'watch'}],
        }
        select = load('ios-simulator').select
        self.assertEqual(select(devices, 'iPhone'), 'new')
        self.assertEqual(select(devices, 'iPad'), 'pad')
        with self.assertRaises(SystemExit):
            select({runtime + '26-4': devices[runtime + '26-4']}, 'iPhone')


class AppMetadataTests(unittest.TestCase):
    def test_reports_wrong_metadata(self):
        with tempfile.TemporaryDirectory() as directory:
            (Path(directory) / 'Info.plist').write_bytes(plistlib.dumps({'MinimumOSVersion': '15.0'}))
            found = '\n'.join(load('check-ios-app').problems(directory))
        for expected in ['MinimumOSVersion', 'UIDeviceFamily', 'one window', 'icon', 'privacy manifest']:
            self.assertIn(expected, found)

    def test_source_property_lists_are_valid(self):
        native = ROOT / 'apps/nextround/src-tauri'
        for path in [native / 'Info.ios.plist', native / 'ios/PrivacyInfo.xcprivacy']:
            plistlib.loads(path.read_bytes())


if __name__ == '__main__':
    unittest.main()
