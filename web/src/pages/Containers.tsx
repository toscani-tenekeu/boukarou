import { A } from '@solidjs/router';
import { PlusIcon } from 'lucide-solid';
import { Match, Switch } from 'solid-js';
import { InstanceTable } from '@/components/app/InstanceTable';
import { QuotaStrip } from '@/components/app/QuotaStrip';
import { LoadError } from '@/components/LoadError';
import { buttonVariants } from '@/components/ui/button';
import { Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyTitle, Skeleton } from '@/components/ui/misc';
import { t } from '@/lib/i18n';
import { createApiResource } from '@/lib/resource';
import type { Instance, Limits, Usage } from '@/lib/types';

const busy = (i: Instance) => ['creating', 'reinstalling', 'deleting'].includes(i.status) || !!i.busy;

export default function Containers() {
  const { data, error } = createApiResource<{ instances: Instance[]; usage: Usage; limits: Limits }>('/api/overview', (d) =>
    d?.instances.some(busy) ? 3000 : 15_000,
  );

  return (
    <>
      <div class="flex flex-wrap items-end justify-between gap-3">
        <div>
          <h2 class="text-2xl font-semibold tracking-tight">{t('My containers')}</h2>
          <p class="text-muted-foreground text-sm">{t('Your Linux containers, with root access over SSH and in the browser.')}</p>
        </div>
        <A href="/new" class={buttonVariants()}>
          <PlusIcon data-icon="inline-start" /> {t('New container')}
        </A>
      </div>

      <LoadError message={error()} />

      <Switch>
        <Match when={data()}>
          {(d) => (
            <>
              <QuotaStrip usage={d().usage} limits={d().limits} />
              <Switch>
                <Match when={d().instances.length}>
                  <InstanceTable items={d().instances} />
                </Match>
                <Match when={true}>
                  <Empty class="rounded-xl border border-dashed">
                    <EmptyHeader>
                      <EmptyTitle>{t('No containers yet')}</EmptyTitle>
                      <EmptyDescription>{t('Create your first one: pick a system and the resources it needs.')}</EmptyDescription>
                    </EmptyHeader>
                    <EmptyContent>
                      <A href="/new" class={buttonVariants()}>
                        <PlusIcon data-icon="inline-start" /> {t('New container')}
                      </A>
                    </EmptyContent>
                  </Empty>
                </Match>
              </Switch>
            </>
          )}
        </Match>
        <Match when={!error()}>
          <Skeleton class="h-20 rounded-xl" />
          <Skeleton class="h-64 rounded-xl" />
        </Match>
      </Switch>
    </>
  );
}
