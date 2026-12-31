"""Validate the iOS signing material and generate the App Store build configuration."""
import importlib.util
import json
import os
from pathlib import Path
import plistlib

spec = importlib.util.spec_from_file_location('testflight', Path(__file__).with_name('testflight-config.py'))
testflight = importlib.util.module_from_spec(spec)
spec.loader.exec_module(testflight)


def validate_certificate(name, certificate_team, team):
    if not name.startswith(('Apple Distribution: ', 'iPhone Distribution: ')):
        raise ValueError('iOS builds need an Apple Distribution certificate; a Mac App Distribution one cannot sign them')
    if certificate_team != team:
        raise ValueError('The distribution certificate must match APPLE_TEAM_ID')


def main():
    directory = Path(os.environ['TESTFLIGHT_DIR'])
    team = os.environ['APPLE_TEAM_ID']
    config = json.loads(Path('apps/nextround/src-tauri/tauri.conf.json').read_text())
    certificate, name, certificate_team = testflight.cert_details(directory / 'app.pem')
    validate_certificate(name, certificate_team, team)
    profile = plistlib.loads(testflight.output('security', 'cms', '-D', '-i', str(directory / 'profile.mobileprovision')))
    app_id = testflight.validate_profile(profile, certificate, team, config['identifier'], 'iOS')
    build = testflight.build_number(int(os.environ['GITHUB_RUN_NUMBER']), int(os.environ['GITHUB_RUN_ATTEMPT']))
    cloud = testflight.cloud_signing.entitlements(profile)
    ios = {'bundleVersion': build, 'developmentTeam': team}
    if cloud:
        (directory / 'ios-entitlements.plist').write_bytes(plistlib.dumps(cloud))
        ios['infoPlist'] = testflight.cloud_signing.write_info(directory / 'Info.cloud.plist')
    (directory / 'tauri.ios-store.json').write_text(json.dumps({'bundle': {'iOS': ios}}))
    (directory / 'metadata.json').write_text(json.dumps({
        'version': config['version'], 'build': build, 'bundle': config['identifier'], 'team': team,
        'platform': 'IOS', 'appId': app_id, 'cloud': cloud}))
    testflight.cloud_signing.report(cloud, 'iPhone and iPad')
    print(f'Validated iOS signing material for {config["identifier"]}, build {build}')


if __name__ == '__main__':
    main()
