"""Check the parts of the built iOS app that Xcode accepts even when they are wrong."""
import json
import plistlib
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import cloud_signing


def problems(app):
    app = Path(app)
    info = plistlib.loads((app / 'Info.plist').read_bytes())
    version = json.loads(Path('apps/nextround/package.json').read_text())['version']
    expected = {
        'CFBundleIdentifier': 'com.stormkiln.nextround',
        'CFBundleShortVersionString': version,
        'MinimumOSVersion': '27.0',
        'UIDeviceFamily': [1, 2],
        'ITSAppUsesNonExemptEncryption': False,
    }
    found = [f'{key} is {info.get(key)!r}, expected {value!r}'
             for key, value in expected.items() if info.get(key) != value]
    if info.get('UIApplicationSceneManifest', {}).get('UIApplicationSupportsMultipleScenes') is not False:
        found.append('The scene manifest must allow exactly one window')
    if len(info.get('UISupportedInterfaceOrientations~ipad', [])) != 4:
        found.append('iPad must support all four orientations')
    if not info.get('CFBundleIcons', {}).get('CFBundlePrimaryIcon'):
        found.append('The app icon is missing')
    if not (app / 'PrivacyInfo.xcprivacy').is_file():
        found.append('The privacy manifest is missing')
    return found


def signing_problems(app, metadata, entitlements):
    """Compare a signed device build with the identity it was meant to have."""
    info = plistlib.loads((Path(app) / 'Info.plist').read_bytes())
    found = []
    if info.get('CFBundleVersion') != metadata['build']:
        found.append(f"CFBundleVersion is {info.get('CFBundleVersion')!r}, expected {metadata['build']!r}")
    if entitlements.get('application-identifier') != metadata['appId']:
        found.append('The app is signed for a different identifier')
    if entitlements.get('get-task-allow'):
        found.append('A store build must not allow debugging')
    return found + cloud_signing.problems(entitlements, info, metadata.get('cloud', {}))


if __name__ == '__main__':
    errors = problems(sys.argv[1])
    if len(sys.argv) == 3:
        directory = Path(sys.argv[2])
        errors += signing_problems(sys.argv[1], json.loads((directory / 'metadata.json').read_text()),
                                   plistlib.loads((directory / 'signed-entitlements.plist').read_bytes()))
    if errors:
        raise SystemExit('\n'.join(errors))
    print('iOS app metadata is correct.')
