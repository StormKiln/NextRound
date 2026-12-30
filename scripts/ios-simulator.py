"""Print a simulator of a device family from `simctl list devices --json`.

usage: ios-simulator.py FAMILY oldest|newest SDK_VERSION

Runtimes newer than the SDK are skipped: Xcode does not support them.
"""
import json
import re
import sys

MINIMUM = 27


def select(devices, family, age, sdk):
    limit = tuple(int(part) for part in sdk.split('.')[:2])
    candidates = []
    for runtime, entries in devices.items():
        match = re.search(r'\.iOS-(\d+)-(\d+)', runtime)
        if not match:
            continue
        version = (int(match[1]), int(match[2]))
        if not (MINIMUM, 0) <= version <= limit:
            continue
        candidates += [(version, device['udid']) for device in entries
                       if device['name'].startswith(family) and device.get('isAvailable', True)]
    if not candidates:
        raise SystemExit(f'No {family} simulator between iOS {MINIMUM} and {sdk} is installed.')
    chosen = (min if age == 'oldest' else max)(version for version, _ in candidates)
    return next(udid for version, udid in candidates if version == chosen)


if __name__ == '__main__':
    print(select(json.load(sys.stdin)['devices'], *sys.argv[1:4]))
