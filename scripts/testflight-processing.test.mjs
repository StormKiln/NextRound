import assert from 'node:assert/strict';
import { test } from 'node:test';
import { pollProcessing, validateRequest } from './testflight-processing.mjs';

const metadata = { version: '1.17.0', build: '1.27.1', bundle: 'com.stormkiln.nextround' };
const build = (state = 'VALID', version = metadata.version, platform = 'MAC_OS') => ({
  data: [
    {
      id: 'build-id',
      attributes: { version: metadata.build, processingState: state },
      relationships: { preReleaseVersion: { data: { id: 'pre-id' } } },
    },
  ],
  included: [{ type: 'preReleaseVersions', id: 'pre-id', attributes: { version, platform } }],
});
const run = (get, options = {}) =>
  pollProcessing({
    metadata,
    app: 'app-id',
    get,
    attempts: 2,
    sleep: async () => {},
    log: () => {},
    ...options,
  });
test('validates complete explicit identity and bounded polling budget', () => {
  assert.equal(validateRequest(metadata, '10'), 10);
  for (const minutes of ['0', '61', '1.5', 'bad'])
    assert.throws(() => validateRequest(metadata, minutes));
  for (const field of ['version', 'build', 'bundle'])
    assert.throws(() => validateRequest({ ...metadata, [field]: '' }, '10'));
});
test('polls pending then returns exact valid identity', async () => {
  let calls = 0;
  const result = await run(async (path, params) => {
    assert.equal(path, 'builds');
    assert.equal(params['filter[app]'], 'app-id');
    assert.equal(params['filter[version]'], metadata.build);
    return build(++calls === 1 ? 'PROCESSING' : 'VALID');
  });
  assert.equal(result.id, 'build-id');
  assert.equal(calls, 2);
});
test('timeout remains pending rather than claiming upload or success', async () => {
  assert.equal(await run(async () => ({ data: [] })), null);
});
test('rejects Apple failure and mismatched marketing version, platform or build', async () => {
  for (const payload of [
    build('INVALID'),
    build('FAILED'),
    build('VALID', '1.16.0'),
    {
      ...build(),
      data: [{ ...build().data[0], attributes: { version: '1.1.1', processingState: 'VALID' } }],
    },
  ])
    await assert.rejects(run(async () => payload));
});
test('keeps builds of the other platform apart even when their numbers coincide', async () => {
  const mac = build('PROCESSING');
  const ios = build('VALID', metadata.version, 'IOS');
  ios.data[0].id = 'ios-build';
  ios.data[0].relationships.preReleaseVersion.data.id = ios.included[0].id = 'ios-pre';
  const both = { data: [...mac.data, ...ios.data], included: [...mac.included, ...ios.included] };
  assert.equal(await run(async () => both), null);
  assert.equal(await run(async () => ios), null);
  const result = await run(async () => both, { metadata: { ...metadata, platform: 'IOS' } });
  assert.equal(result.id, 'ios-build');
  assert.throws(() => validateRequest({ ...metadata, platform: 'TV_OS' }, '10'));
});
test('rejects ambiguous build responses and missing identity relationships', async () => {
  await assert.rejects(run(async () => ({ ...build(), data: [...build().data, ...build().data] })));
  await assert.rejects(run(async () => ({ ...build(), included: [] })));
});

test('polling stops at the elapsed budget even when API calls are slow', async () => {
  let now = 0;
  let calls = 0;
  const result = await run(
    async () => {
      calls++;
      now += 20_000;
      return build('PROCESSING');
    },
    {
      attempts: 4,
      waitMs: 30_000,
      now: () => now,
      sleep: async (ms) => {
        now += ms;
      },
    },
  );
  assert.equal(result, null);
  assert.equal(calls, 1);
  assert.equal(now, 30_000);
});
