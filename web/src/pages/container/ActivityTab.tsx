import { For, Show } from 'solid-js';
import { EventList } from '@/components/app/EventList';
import { Card, CardContent } from '@/components/ui/card';
import { Skeleton } from '@/components/ui/misc';
import { createApiResource } from '@/lib/resource';
import type { EventItem, Instance } from '@/lib/types';

export function ActivityTab(props: { inst: Instance }) {
  const { data } = createApiResource<{ events: EventItem[] }>(() => `/api/instances/${props.inst.id}/events`, 15_000);
  return (
    <Card class="py-0">
      <CardContent class="px-0">
        <Show
          when={data()}
          fallback={
            <div class="flex flex-col gap-2 p-4">
              <For each={[1, 2, 3, 4, 5, 6]}>{() => <Skeleton class="h-6" />}</For>
            </div>
          }
        >
          {(d) => <EventList events={d().events} />}
        </Show>
      </CardContent>
    </Card>
  );
}
