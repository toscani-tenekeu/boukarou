import { HistoryIcon, RotateCcwIcon, Trash2Icon } from 'lucide-solid';
import { createMemo, createSignal, For, Match, Show, Switch } from 'solid-js';
import { ConfirmDialog } from '@/components/app/ConfirmDialog';
import { Button } from '@/components/ui/button';
import { Card, CardAction, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card';
import { Input } from '@/components/ui/input';
import { Skeleton, Spinner } from '@/components/ui/misc';
import { toast } from '@/components/ui/sonner';
import { del, messageOf, post } from '@/lib/api';
import { date } from '@/lib/format';
import { t } from '@/lib/i18n';
import { createApiResource } from '@/lib/resource';
import type { Detail, Snapshot } from '@/lib/types';

export function SnapshotsTab(props: { d: Detail; onChanged: () => void }) {
  const inst = () => props.d.instance;
  const list = createApiResource<{ snapshots: Snapshot[] }>(() => `/api/instances/${inst().id}/snapshots`);
  const snaps = createMemo(() => [...(list.data()?.snapshots ?? [])].sort((a, b) => b.createdAt - a.createdAt));
  const max = () => props.d.limits.maxSnapshots;
  const full = () => max() != null && snaps().length >= max()!;

  const [name, setName] = createSignal('');
  const [busy, setBusy] = createSignal(false);
  const [restoring, setRestoring] = createSignal<Snapshot | null>(null);
  const [removing, setRemoving] = createSignal<Snapshot | null>(null);

  async function create(e: Event) {
    e.preventDefault();
    setBusy(true);
    try {
      await post(`/api/instances/${inst().id}/snapshots`, { name: name().trim() || undefined });
      setName('');
      toast.success(t('Snapshot created'));
      await list.reload();
    } catch (failure) {
      toast.error(messageOf(failure));
    }
    setBusy(false);
  }

  return (
    <>
      <Card>
        <CardHeader>
          <CardTitle class="flex items-center gap-2">
            <HistoryIcon class="size-4" /> {t('Take a snapshot')}
          </CardTitle>
          <CardDescription>{t('A snapshot saves the whole disk as it is now. Restoring it rolls the container back.')}</CardDescription>
          <CardAction class="text-muted-foreground font-mono text-sm">
            {snaps().length} / {max() == null ? '∞' : max()}
          </CardAction>
        </CardHeader>
        <CardContent class="flex flex-col gap-3">
          <form class="flex gap-2" onSubmit={create}>
            <Input value={name()} onValue={setName} class="font-mono" placeholder={t('Name (optional)')} maxlength={63} disabled={full()} />
            <Button type="submit" disabled={busy() || full()}>
              <Show when={busy()} fallback={<HistoryIcon data-icon="inline-start" />}>
                <Spinner data-icon="inline-start" />
              </Show>{' '}
              {t('Take snapshot')}
            </Button>
          </form>
          <Show when={full()}>
            <p class="text-muted-foreground text-sm">{t('You reached your snapshot limit for this container. Delete one to take another.')}</p>
          </Show>
        </CardContent>
      </Card>

      <Card class="py-0">
        <CardContent class="px-0">
          <Switch>
            <Match when={!list.data()}>
              <div class="flex flex-col gap-2 p-4">
                <For each={[1, 2, 3]}>{() => <Skeleton class="h-10" />}</For>
              </div>
            </Match>
            <Match when={!snaps().length}>
              <p class="text-muted-foreground p-6 text-sm">{t('No snapshots yet.')}</p>
            </Match>
            <Match when={true}>
              <ul class="divide-y">
                <For each={snaps()}>
                  {(s) => (
                    <li class="flex flex-wrap items-center gap-3 px-4 py-3">
                      <div class="min-w-0 flex-1">
                        <div class="truncate font-mono text-sm">{s.name}</div>
                        <div class="text-muted-foreground text-xs">{date(s.createdAt)}</div>
                      </div>
                      <Button size="sm" variant="outline" onClick={() => setRestoring(s)}>
                        <RotateCcwIcon data-icon="inline-start" /> {t('Restore')}
                      </Button>
                      <Button size="sm" variant="outline" class="text-destructive" onClick={() => setRemoving(s)}>
                        <Trash2Icon data-icon="inline-start" /> {t('Delete')}
                      </Button>
                    </li>
                  )}
                </For>
              </ul>
            </Match>
          </Switch>
        </CardContent>
      </Card>

      <ConfirmDialog
        open={!!restoring()}
        onOpenChange={(v) => !v && setRestoring(null)}
        title={t('Restore {s}?', { s: restoring()?.name ?? '' })}
        description={t('Everything written since {d} is lost. The container restarts in the state it had then.', { d: date(restoring()?.createdAt) })}
        action={t('Restore snapshot')}
        word={inst().name}
        destructive
        confirm={async () => {
          await post(`/api/instances/${inst().id}/snapshots/${encodeURIComponent(restoring()!.name)}/restore`);
          toast.success(t('Snapshot restored'));
          props.onChanged();
        }}
      />
      <ConfirmDialog
        open={!!removing()}
        onOpenChange={(v) => !v && setRemoving(null)}
        title={t('Delete {s}?', { s: removing()?.name ?? '' })}
        description={t('The snapshot is removed for good.')}
        action={t('Delete snapshot')}
        destructive
        confirm={async () => {
          await del(`/api/instances/${inst().id}/snapshots/${encodeURIComponent(removing()!.name)}`);
          await list.reload();
        }}
      />
    </>
  );
}
