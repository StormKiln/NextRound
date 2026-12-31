import datetime
import json
import os
from pathlib import Path
import plistlib
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / 'scripts'))
import cloud_signing as cloud  # noqa: E402

D = 'com.apple.developer.'
GRANTED = {D + 'icloud-services': '*', D + 'icloud-container-identifiers': [cloud.CONTAINER],
           D + 'icloud-container-environment': ['Development', 'Production'], 'aps-environment': 'production'}


class CloudSigningTests(unittest.TestCase):
    def test_a_profile_without_icloud_leaves_sync_out(self):
        self.assertEqual(cloud.entitlements({'Entitlements': {'get-task-allow': False}}), {})
        self.assertEqual(cloud.problems({}, {}, {}), [])

    def test_a_profile_with_icloud_grants_exactly_what_sync_needs(self):
        granted = cloud.entitlements({'Entitlements': GRANTED})
        self.assertEqual(granted, {D + 'icloud-services': ['CloudKit'],
                                   D + 'icloud-container-identifiers': [cloud.CONTAINER],
                                   D + 'icloud-container-environment': 'Production',
                                   'aps-environment': 'production'})
        for change in [{D + 'icloud-container-identifiers': ['iCloud.other']}, {D + 'icloud-services': ['CloudDocuments']},
                       {D + 'icloud-container-environment': 'Development'}]:
            with self.subTest(change=change), self.assertRaises(ValueError):
                cloud.entitlements({'Entitlements': {**GRANTED, **change}})

    def test_the_key_and_the_entitlements_must_come_together(self):
        expected = cloud.entitlements({'Entitlements': GRANTED})
        info = {cloud.INFO_KEY: cloud.CONTAINER}
        self.assertEqual(cloud.problems(expected, info, expected), [])
        self.assertTrue(cloud.problems(expected, {}, expected))
        self.assertTrue(cloud.problems({}, info, expected))
        self.assertTrue(cloud.problems({}, info, {}))
        self.assertTrue(cloud.problems(expected, {}, {}))

    def test_the_github_download_needs_a_matching_developer_id_profile(self):
        previous = os.getcwd()
        self.addCleanup(os.chdir, previous)
        os.chdir(ROOT)
        profile = {'Platform': ['OSX'], 'ProvisionsAllDevices': True, 'TeamIdentifier': ['TEAM123'],
                   'ExpirationDate': datetime.datetime(2044, 1, 1), 'DeveloperCertificates': [b'certificate'],
                   'Entitlements': {**GRANTED, D + 'team-identifier': 'TEAM123',
                                    'com.apple.application-identifier': 'TEAM123.com.stormkiln.nextround'}}
        arguments = (b'certificate', 'com.stormkiln.nextround', 'Developer ID Application: Test')
        with tempfile.TemporaryDirectory() as directory:
            directory = Path(directory)
            plain = cloud.direct_config(None, None, *arguments[1:], directory)
            self.assertEqual(plain, {'bundle': {'macOS': {'signingIdentity': arguments[2]}}})
            config = cloud.direct_config(profile, *arguments, directory)['bundle']['macOS']
            signed = plistlib.loads(Path(config['entitlements']).read_bytes())
            self.assertTrue(signed['com.apple.security.automation.apple-events'])
            self.assertEqual(signed['com.apple.application-identifier'], 'TEAM123.com.stormkiln.nextround')
            info = plistlib.loads(Path(config['infoPlist']).read_bytes())
            self.assertEqual(cloud.problems(signed, info, cloud.entitlements(profile)), [])
            for change in [{'ProvisionsAllDevices': False}, {'Platform': ['iOS']}, {'DeveloperCertificates': []},
                           {'TeamIdentifier': ['OTHER']}, {'ExpirationDate': datetime.datetime(2000, 1, 1)},
                           {'Entitlements': {key: value for key, value in profile['Entitlements'].items()
                                             if 'icloud' not in key}}]:
                with self.subTest(change=change), self.assertRaises(ValueError):
                    cloud.direct_config({**profile, **change}, *arguments, directory)

    def test_the_container_has_one_name_everywhere(self):
        self.assertIn(cloud.INFO_KEY, (ROOT / 'apps/nextround/src-tauri/native/sync.m').read_text())
        for path in ['docs/icloud.md']:
            self.assertIn(cloud.CONTAINER, (ROOT / path).read_text())
        config = json.loads((ROOT / 'apps/nextround/src-tauri/tauri.conf.json').read_text())
        self.assertEqual(cloud.CONTAINER, 'iCloud.' + config['identifier'])
