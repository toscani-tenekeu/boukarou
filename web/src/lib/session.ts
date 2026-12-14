import { createSignal } from 'solid-js';
import { api } from './api';
import type { User } from './types';

const [user, setUser] = createSignal<User | null>(null);
const [version, setVersion] = createSignal('');
const [ready, setReady] = createSignal(false);

/** The signed-in user, or null. */
export { user, setUser, version, ready };

export async function refreshSession() {
  const me = await api<{ user: User | null; version: string }>('/api/auth/me').catch(() => ({ user: null, version: '' }));
  setUser(me.user);
  setVersion(me.version);
  setReady(true);
  return me.user;
}
