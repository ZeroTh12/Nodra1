import type { AppState } from './types';

/** The host's last state message, or null before the first one arrives. */
export let state: AppState | null = null;

export function setState(next: AppState | null): void {
  state = next;
}

/** The state once the host has sent at least one, for calls that only run after that. */
export function liveState(): AppState {
  if (!state) throw new Error('host state is not ready yet');
  return state;
}
