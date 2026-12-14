import { SearchIcon } from 'lucide-solid';
import { createMemo, createSignal, Show } from 'solid-js';
import { InstanceTable } from '@/components/app/InstanceTable';
import { LoadError } from '@/components/LoadError';
import { InputGroup, InputGroupAddon, InputGroupInput } from '@/components/ui/input';
import { Skeleton } from '@/components/ui/misc';
import { t } from '@/lib/i18n';
import { createApiResource } from '@/lib/resource';
import type { Instance } from '@/lib/types';

export default function AdminContainers() {
  const { data, error } = createApiResource<{ instances: Instance[] }>('/api/admin/instances', (d) =>
    d?.instances.some((i) => ['creating', 'reinstalling', 'deleting'].includes(i.status)) ? 3000 : 15_000,
  );
  const [q, setQ] = createSignal('');
  const items = createMemo(() => {
    const needle = q().trim().toLowerCase();
    const all = data()?.instances ?? [];
    return needle
      ? all.filter((i) => [i.name, i.owner?.username, i.ipv4, i.image.name, String(i.sshPort)].some((v) => v?.toLowerCase().includes(needle)))
      : all;
  });

  return (
    <>
      <div class="flex flex-wrap items-end justify-between gap-3">
        <div>
          <h2 class="text-2xl font-semibold tracking-tight">{t('All containers')}</h2>
          <p class="text-muted-foreground text-sm">{t('Every container on this server. Open one to manage it as its owner would.')}</p>
        </div>
        <InputGroup class="w-full sm:w-72">
          <InputGroupAddon>
            <SearchIcon />
          </InputGroupAddon>
          <InputGroupInput value={q()} onValue={setQ} placeholder={t('Search name, owner, IP, port…')} />
        </InputGroup>
      </div>
      <LoadError message={error()} />
      <Show
        when={data()}
        fallback={
          <Show when={!error()}>
            <Skeleton class="h-64 rounded-xl" />
          </Show>
        }
      >
        <Show when={items().length} fallback={<p class="text-muted-foreground rounded-xl border border-dashed p-6 text-sm">{t('No containers.')}</p>}>
          <InstanceTable items={items()} showOwner />
        </Show>
      </Show>
    </>
  );
}
