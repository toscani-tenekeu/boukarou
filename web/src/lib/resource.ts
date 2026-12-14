import { createSignal, on, onCleanup, createEffect } from 'solid-js';
import { api, messageOf } from './api';

/**
 * Loads an API resource and keeps it fresh while the component lives. `poll` is a delay in ms, or a
 * function of the current data that returns one (or false to stop), so busy containers refresh faster.
 * When `path` is a function, a new path reloads the resource.
 */
export function createApiResource<T>(
  path: string | (() => string),
  poll: number | false | ((data: T | null) => number | false) = false,
) {
  const [data, setData] = createSignal<T | null>(null);
  const [error, setError] = createSignal('');
  const [loading, setLoading] = createSignal(true);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let request = 0;
  let stopped = false;

  const url = () => (typeof path === 'function' ? path() : path);

  async function reload() {
    const current = ++request;
    clearTimeout(timer);
    try {
      const result = await api<T>(url());
      if (current !== request) return;
      setData(() => result);
      setError('');
    } catch (failure) {
      if (current === request) setError(messageOf(failure));
    } finally {
      if (current === request) {
        setLoading(false);
        schedule();
      }
    }
  }

  function schedule() {
    if (stopped) return;
    const delay = typeof poll === 'function' ? poll(data()) : poll;
    if (delay) timer = setTimeout(() => (document.hidden ? schedule() : void reload()), delay);
  }

  createEffect(
    on(url, () => {
      setLoading(true);
      void reload();
    }),
  );
  onCleanup(() => {
    stopped = true;
    clearTimeout(timer);
    request++;
  });

  return { data, error, loading, reload };
}
