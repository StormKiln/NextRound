"""Turn on iCloud sync in a signed build when its provisioning profile allows it.

The app only touches CloudKit when its Info.plist names the container, because CloudKit stops an app
that lacks the entitlements. So the key and the entitlements are always added together, or not at all.
"""
import datetime
import json
import os
from pathlib import Path
import plistlib
import sys

CONTAINER = 'iCloud.com.stormkiln.nextround'
INFO_KEY = 'NextRoundCloudContainer'
PREFIX = 'com.apple.developer.'
PUSH_KEYS = ('aps-environment', PREFIX + 'aps-environment')


def as_list(value):
    return value if isinstance(value, list) else [] if value is None else [value]


def entitlements(profile):
    """The iCloud entitlements that a profile grants; empty when it was made without iCloud."""
    granted = profile.get('Entitlements', {})
    services = as_list(granted.get(PREFIX + 'icloud-services'))
    containers = as_list(granted.get(PREFIX + 'icloud-container-identifiers'))
    if not services and not containers:
        return {}
    if not {'*', 'CloudKit'} & set(services) or CONTAINER not in containers:
        raise ValueError(f'The provisioning profile has iCloud, but not CloudKit with the container {CONTAINER}. '
                         'Assign it to the App ID and create the profile again')
    if 'Production' not in as_list(granted.get(PREFIX + 'icloud-container-environment', 'Production')):
        raise ValueError('The provisioning profile does not allow the iCloud production environment')
    result = {PREFIX + 'icloud-services': ['CloudKit'],
              PREFIX + 'icloud-container-identifiers': [CONTAINER],
              PREFIX + 'icloud-container-environment': 'Production'}
    # Notifications of changes make other devices update sooner. Sync works without them.
    result.update({key: granted[key] for key in PUSH_KEYS if key in granted})
    return result


def report(cloud, name):
    if cloud:
        print(f'iCloud sync is included in the {name} build.')
    else:
        print(f'::warning title=iCloud sync is not included::The provisioning profile for the {name} build has no '
              'iCloud entitlement, so sync is unavailable in this build. See docs/icloud.md.')


def problems(signed, info, expected):
    """Compare a finished build with the iCloud entitlements it was meant to have."""
    found = [f'Entitlement {key} is {signed.get(key)!r}, expected {value!r}'
             for key, value in expected.items() if signed.get(key) != value]
    container = CONTAINER if expected else None
    if info.get(INFO_KEY) != container:
        found.append(f'{INFO_KEY} is {info.get(INFO_KEY)!r}, expected {container!r}')
    if not expected and signed.get(PREFIX + 'icloud-services'):
        found.append('The app has iCloud entitlements that its profile does not grant')
    return found


def write_info(path, base=None):
    info = plistlib.loads(Path(base).read_bytes()) if base else {}
    path.write_bytes(plistlib.dumps({**info, INFO_KEY: CONTAINER}))
    return str(path.resolve())


def direct_config(profile, certificate, bundle, identity, directory):
    """Signing configuration for the GitHub download, which needs a Developer ID profile for iCloud."""
    signing = {'signingIdentity': identity}
    if profile is not None:
        granted = profile.get('Entitlements', {})
        app_id = granted.get(PREFIX[:-len('developer.')] + 'application-identifier', '')
        team = granted.get(PREFIX + 'team-identifier')
        if not profile.get('ProvisionsAllDevices') or 'OSX' not in profile.get('Platform', []):
            raise ValueError('A Developer ID provisioning profile for macOS is required')
        if not app_id.endswith('.' + bundle) or not team or profile.get('TeamIdentifier') != [team]:
            raise ValueError('The Developer ID profile does not match the app')
        if certificate not in profile.get('DeveloperCertificates', []):
            raise ValueError('The Developer ID certificate is not included in the provisioning profile')
        if profile['ExpirationDate'] <= datetime.datetime.now(datetime.timezone.utc).replace(tzinfo=None):
            raise ValueError('The Developer ID provisioning profile has expired')
        cloud = entitlements(profile)
        if not cloud:
            raise ValueError('The Developer ID provisioning profile has no iCloud entitlement')
        base = plistlib.loads(Path('apps/nextround/src-tauri/Entitlements.plist').read_bytes())
        path = directory / 'entitlements.plist'
        path.write_bytes(plistlib.dumps({**base, **cloud, 'com.apple.application-identifier': app_id,
                                         PREFIX + 'team-identifier': team}))
        signing.update({'entitlements': str(path), 'infoPlist': write_info(directory / 'Info.cloud.plist'),
                        'files': {'embedded.provisionprofile': str(directory / 'embedded.provisionprofile')}})
    return {'bundle': {'macOS': signing}}


def main():
    command, directory = sys.argv[1], Path(sys.argv[2])
    if command == 'sample':
        # Lets CI prove that the settings reach an unsigned iOS build.
        cloud = {PREFIX + 'icloud-services': ['CloudKit'], PREFIX + 'icloud-container-identifiers': [CONTAINER]}
        directory.mkdir(parents=True, exist_ok=True)
        (directory / 'entitlements.plist').write_bytes(plistlib.dumps(cloud))
        info = write_info(directory / 'Info.cloud.plist')
        (directory / 'tauri.json').write_text(json.dumps({'bundle': {'iOS': {'infoPlist': info}}}))
    elif command == 'direct':
        profile_path = directory / 'embedded.provisionprofile'
        profile = certificate = None
        if profile_path.exists():
            import subprocess
            profile = plistlib.loads(subprocess.check_output(['security', 'cms', '-D', '-i', str(profile_path)]))
            certificate = (directory / 'certificate.der').read_bytes()
            profile_path.chmod(0o644)
        bundle = json.loads(Path('apps/nextround/src-tauri/tauri.conf.json').read_text())['identifier']
        config = direct_config(profile, certificate, bundle, os.environ['APPLE_SIGNING_IDENTITY'], directory)
        (directory / 'signing.json').write_text(json.dumps(config))
        report(profile, 'GitHub')
    elif command == 'check':
        # check DIRECTORY APP: the directory holds the expected and the signed entitlements.
        app = Path(sys.argv[3])
        info = plistlib.loads((app / 'Contents/Info.plist').read_bytes())
        path = directory / 'entitlements.plist'
        everything = plistlib.loads(path.read_bytes()) if path.exists() else {}
        expected = {key: value for key, value in everything.items() if 'icloud' in key or key in PUSH_KEYS}
        found = problems(plistlib.loads((directory / 'signed-entitlements.plist').read_bytes()), info, expected)
        if found:
            raise SystemExit('\n'.join(found))
    else:
        raise SystemExit(f'Unknown command: {command}')


if __name__ == '__main__':
    main()
