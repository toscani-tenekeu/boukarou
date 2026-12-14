import { CircleAlertIcon, TriangleAlertIcon } from 'lucide-solid';
import { For, Match, Show, Switch } from 'solid-js';
import { Empty, EmptyDescription, EmptyHeader, EmptyTitle } from '@/components/ui/misc';
import { EVENT_LABELS } from '@/lib/events';
import { shortDate } from '@/lib/format';
import { t } from '@/lib/i18n';
import type { EventItem } from '@/lib/types';

export function EventList(props: { events: EventItem[]; showUser?: boolean }) {
  return (
    <Show
      when={props.events.length}
      fallback={
        <Empty>
          <EmptyHeader>
            <EmptyTitle>{t('Nothing yet')}</EmptyTitle>
            <EmptyDescription>{t('Actions show up here as they happen.')}</EmptyDescription>
          </EmptyHeader>
        </Empty>
      }
    >
      <ul class="divide-y">
        <For each={props.events}>
          {(e) => (
            <li class="flex items-start gap-3 px-4 py-2.5 text-sm">
              <time class="text-muted-foreground w-28 shrink-0 font-mono text-xs leading-5 tabular-nums">{shortDate(e.at)}</time>
              <Switch>
                <Match when={e.level === 'error'}>
                  <CircleAlertIcon class="text-destructive mt-0.5 size-4 shrink-0" />
                </Match>
                <Match when={e.level === 'warning'}>
                  <TriangleAlertIcon class="mt-0.5 size-4 shrink-0 text-amber-500" />
                </Match>
              </Switch>
              <div class="min-w-0 flex-1">
                <span class="font-medium">{t(EVENT_LABELS[e.action] ?? e.action)}</span>
                <Show when={e.message}>
                  <span class="text-muted-foreground break-words"> · {e.message}</span>
                </Show>
              </div>
              <Show when={props.showUser && (e.user || e.actor)}>
                <span class="text-muted-foreground shrink-0 font-mono text-xs">{e.actor ?? e.user}</span>
              </Show>
            </li>
          )}
        </For>
      </ul>
    </Show>
  );
}
