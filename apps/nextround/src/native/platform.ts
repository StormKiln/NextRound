/** Set by the Tauri CLI while it builds the frontend, so the desktop and iOS bundles differ. */
export const ios = import.meta.env.TAURI_ENV_PLATFORM === 'ios';

export function nameDevice(isIos: boolean, userAgent: string) {
  if (!isIos) return 'Mac';
  // iPad web views identify as a Mac by default; only iPhone names itself reliably.
  return userAgent.includes('iPhone') ? 'iPhone' : 'iPad';
}
export const deviceName = nameDevice(ios, globalThis.navigator?.userAgent ?? '');
