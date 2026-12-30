import datetime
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
    def test_picks_the_oldest_or_newest_runtime_that_xcode_supports(self):
        runtime = 'com.apple.CoreSimulator.SimRuntime.iOS-'
        devices = {
            runtime + '26-4': [{'name': 'iPhone 17', 'udid': 'old'}],
            runtime + '27-0': [{'name': 'iPhone 18', 'udid': 'first'}, {'name': 'iPad Pro', 'udid': 'pad'}],
            runtime + '27-2': [{'name': 'iPhone 18', 'udid': 'new'}],
            runtime + '27-10': [{'name': 'iPhone 18', 'udid': 'beyond'}],
            'com.apple.CoreSimulator.SimRuntime.watchOS-27-0': [{'name': 'iPhone?', 'udid': 'watch'}],
        }
        select = load('ios-simulator').select
        self.assertEqual(select(devices, 'iPhone', 'newest', '27.2'), 'new')
        self.assertEqual(select(devices, 'iPhone', 'newest', '27.1'), 'first')
        self.assertEqual(select(devices, 'iPhone', 'oldest', '27.2'), 'first')
        self.assertEqual(select(devices, 'iPad', 'newest', '27.2'), 'pad')
        with self.assertRaises(SystemExit):
            select({runtime + '26-4': devices[runtime + '26-4']}, 'iPhone', 'newest', '27.2')


class AppMetadataTests(unittest.TestCase):
    def test_reports_wrong_metadata(self):
        with tempfile.TemporaryDirectory() as directory:
            (Path(directory) / 'Info.plist').write_bytes(plistlib.dumps({'MinimumOSVersion': '15.0'}))
            found = '\n'.join(load('check-ios-app').problems(directory))
        for expected in ['MinimumOSVersion', 'UIDeviceFamily', 'one window', 'icon', 'privacy manifest']:
            self.assertIn(expected, found)

    def test_reports_wrong_signing(self):
        metadata = {'build': '1.7.1', 'appId': 'TEAM123.com.stormkiln.nextround'}
        check = load('check-ios-app').signing_problems
        with tempfile.TemporaryDirectory() as directory:
            (Path(directory) / 'Info.plist').write_bytes(plistlib.dumps({'CFBundleVersion': '1.7.1'}))
            self.assertEqual(check(directory, metadata, {'application-identifier': metadata['appId']}), [])
            self.assertEqual(len(check(directory, {**metadata, 'build': '1.8.1'},
                                       {'application-identifier': 'OTHER.app', 'get-task-allow': True})), 3)

    def test_source_property_lists_are_valid(self):
        native = ROOT / 'apps/nextround/src-tauri'
        for path in [native / 'Info.ios.plist', native / 'ios/PrivacyInfo.xcprivacy']:
            plistlib.loads(path.read_bytes())


class SigningTests(unittest.TestCase):
    def test_accepts_only_app_store_profiles_for_ios(self):
        validate = load('testflight-config').validate_profile
        profile = {'Platform': ['iOS', 'xrOS', 'visionOS'], 'TeamIdentifier': ['TEAM123'],
                   'ApplicationIdentifierPrefix': ['TEAM123'], 'ExpirationDate': datetime.datetime(2035, 1, 1),
                   'DeveloperCertificates': [b'certificate'],
                   'Entitlements': {'application-identifier': 'TEAM123.com.stormkiln.nextround',
                                    'com.apple.developer.team-identifier': 'TEAM123', 'get-task-allow': False}}
        arguments = (b'certificate', 'TEAM123', 'com.stormkiln.nextround', 'iOS')
        self.assertEqual(validate(profile, *arguments), 'TEAM123.com.stormkiln.nextround')
        for change in [{'Platform': ['OSX']}, {'ProvisionedDevices': ['device']}, {'DeveloperCertificates': []}]:
            with self.subTest(change=change), self.assertRaises(ValueError):
                validate({**profile, **change}, *arguments)

    def test_requires_a_certificate_that_can_sign_ios(self):
        validate = load('ios-signing').validate_certificate
        validate('Apple Distribution: Example (TEAM123)', 'TEAM123', 'TEAM123')
        for name, team in [('3rd Party Mac Developer Application: Example', 'TEAM123'),
                           ('Apple Distribution: Example', 'OTHER')]:
            with self.subTest(name=name), self.assertRaises(ValueError):
                validate(name, team, 'TEAM123')


if __name__ == '__main__':
    unittest.main()
