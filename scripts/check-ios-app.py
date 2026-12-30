"""Check the parts of the built iOS app that Xcode accepts even when they are wrong."""
import json
import plistlib
import sys
from pathlib import Path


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


if __name__ == '__main__':
    if errors := problems(sys.argv[1]):
        raise SystemExit('\n'.join(errors))
    print('iOS app metadata is correct.')
