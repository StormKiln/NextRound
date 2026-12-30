export function preRelease(payload, build) {
  const id = build.relationships?.preReleaseVersion?.data?.id;
  return payload.included?.find((item) => item.type === 'preReleaseVersions' && item.id === id);
}
export function validateRequest(metadata, waitMinutes) {
  if (
    !/^\d+\.\d+\.\d+$/.test(metadata.version ?? '') ||
    !/^\d+(\.\d+){0,2}$/.test(metadata.build ?? '') ||
    !/^[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)+$/.test(metadata.bundle ?? '')
  )
    throw new Error('Provide a marketing version (x.y.z), build number and bundle identifier.');
  if (!['MAC_OS', 'IOS'].includes(metadata.platform ?? 'MAC_OS'))
    throw new Error('Platform must be MAC_OS or IOS.');
  const minutes = Number(waitMinutes);
  if (!Number.isInteger(minutes) || minutes < 1 || minutes > 60)
    throw new Error('Wait minutes must be an integer from 1 to 60.');
  return minutes;
}
export async function pollProcessing({
  metadata,
  app,
  get,
  attempts,
  sleep,
  log,
  waitMs = attempts * 15000,
  now = Date.now,
}) {
  const deadline = now() + waitMs;
  let previous;
  for (let attempt = 0; attempt < attempts; attempt++) {
    if (now() >= deadline) return null;
    let payload;
    try {
      payload = await get(
        'builds',
        {
          'filter[app]': app,
          'filter[version]': metadata.build,
          include: 'preReleaseVersion',
        },
        Math.max(1, Math.min(30000, deadline - now())),
      );
    } catch (error) {
      if (now() >= deadline && error?.name === 'TimeoutError') return null;
      throw error;
    }
    // The macOS and iOS apps share one App Store Connect record, so their build numbers may coincide.
    const platform = metadata.platform ?? 'MAC_OS';
    const matches = payload.data.filter((item) => {
      const found = preRelease(payload, item);
      return !found || found.attributes.platform === platform;
    });
    if (matches.length > 1) throw new Error('Multiple builds matched the requested identity.');
    const build = matches[0];
    if (build) {
      const pre = preRelease(payload, build);
      if (
        build.attributes.version !== metadata.build ||
        pre?.attributes.version !== metadata.version
      )
        throw new Error(
          'Apple build identity does not match the requested marketing version and build.',
        );
    }
    const state = build?.attributes.processingState ?? 'NOT_VISIBLE_YET';
    if (state !== previous) log(`Build processing: ${state}`);
    previous = state;
    if (state === 'VALID') return { id: build.id, ...metadata };
    if (['FAILED', 'INVALID'].includes(state))
      throw new Error(`Apple rejected build processing: ${state}`);
    if (attempt + 1 < attempts) await sleep(Math.max(0, Math.min(15000, deadline - now())));
  }
  return null;
}
