"""Print the newest available simulator of a device family from `simctl list devices --json`."""
import json
import re
import sys

MINIMUM = 27


def select(devices, family):
    candidates = []
    for runtime, entries in devices.items():
        match = re.search(r'\.iOS-(\d+)-(\d+)', runtime)
        if not match or int(match[1]) < MINIMUM:
            continue
        version = (int(match[1]), int(match[2]))
        candidates += [(version, device['udid']) for device in entries
                       if device['name'].startswith(family) and device.get('isAvailable', True)]
    if not candidates:
        raise SystemExit(f'No {family} simulator with iOS {MINIMUM} or later is installed.')
    newest = max(version for version, _ in candidates)
    return next(udid for version, udid in candidates if version == newest)


if __name__ == '__main__':
    print(select(json.load(sys.stdin)['devices'], sys.argv[1]))
