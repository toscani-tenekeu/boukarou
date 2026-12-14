import { HistoryIcon } from 'lucide-solid';
import { createMemo, createSignal, Show } from 'solid-js';
import { EventList } from '@/components/app/EventList';
import { LoadError } from '@/components/LoadError';
import { Button } from '@/components/ui/button';
import { Card, CardContent } from '@/components/ui/card';
import { Skeleton, Spinner } from '@/components/ui/misc';
import { api } from '@/lib/api';
import { t } from '@/lib/i18n';
import { createApiResource } from '@/lib/resource';
import type { EventItem } from '@/lib/types';

export default function Activity() {
  const { data, error } = createApiResource<{ events: EventItem[] }>('/api/admin/events');
  const [more, setMore] = createSignal<EventItem[]>([]);
  const [end, setEnd] = createSignal(false);
  const [busy, setBusy] = createSignal(false);
  const events = createMemo(() => [...(data()?.events ?? []), ...more()]);

  async function loadOlder() {
    setBusy(true);
    const list = events();
    const r = await api<{ events: EventItem[] }>(`/api/admin/events?before=${list[list.length - 1]!.id}`).catch(() => ({ events: [] as EventItem[] }));
    setMore([...more(), ...r.events]);
    if (r.events.length < 100) setEnd(true);
    setBusy(false);
  }

  return (
    <>
      <div>
        <h2 class="text-2xl font-semibold tracking-tight">{t('Activity')}</h2>
        <p class="text-muted-foreground text-sm">{t('Sign-ins, container operations and admin changes. Kept for 180 days.')}</p>
      </div>
      <LoadError message={error()} />
      <Show
        when={data()}
        fallback={
          <Show when={!error()}>
            <Skeleton class="h-96 rounded-xl" />
          </Show>
        }
      >
        <Card class="py-0">
          <CardContent class="px-0">
            <EventList events={events()} showUser />
          </CardContent>
        </Card>
      </Show>
      <Show when={events().length >= 100 && !end()}>
        <div class="flex justify-center">
          <Button variant="outline" disabled={busy()} onClick={loadOlder}>
            <Show when={busy()} fallback={<HistoryIcon data-icon="inline-start" />}>
              <Spinner data-icon="inline-start" />
            </Show>{' '}
            {t('Load older')}
          </Button>
        </div>
      </Show>
    </>
  );
}
