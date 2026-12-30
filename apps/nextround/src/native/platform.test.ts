import { expect, it } from 'vitest';
import { nameDevice } from './platform';

it('names the device the app is running on', () => {
  const ipad = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15';
  expect(nameDevice(false, ipad)).toBe('Mac');
  expect(nameDevice(true, ipad)).toBe('iPad');
  expect(nameDevice(true, 'Mozilla/5.0 (iPhone; CPU iPhone OS 27_0 like Mac OS X)')).toBe('iPhone');
});
