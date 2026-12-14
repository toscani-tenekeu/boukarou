import { A } from '@solidjs/router';
import {
  ActivityIcon, ChevronRightIcon, ClockIcon, ContainerIcon, CpuIcon, HardDriveIcon, MemoryStickIcon, MonitorIcon, ServerIcon,
  TriangleAlertIcon, UserPlusIcon,
} from 'lucide-solid';
import { For, Show } from 'solid-js';
import { EventList } from '@/components/app/EventList';
import { InOut } from '@/components/app/InOut';
import { LoadError } from '@/components/LoadError';
import { Alert, AlertDescription } from '@/components/ui/alert';
import { buttonVariants } from '@/components/ui/button';
import { Card, CardAction, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card';
import { Progress, Skeleton } from '@/components/ui/misc';
import { bytes, duration, memory } from '@/lib/format';
import { t } from '@/lib/i18n';
import { createApiResource } from '@/lib/resource';
import type { EventItem } from '@/lib/types';

type Data = {
  host: { hostname: string; cpus: number; load: number[]; memTotal: number; memFree: number; uptime: number; platform: string };
  runtime: { ok: boolean; server?: string; version?: string; storageDriver?: string; error?: string };
  pool: { used: number; total: number } | null;
  project: string;
  network: string;
  counts: { total: number; running: number; stopped: number; failed: number; cpu: number; memory_mb: number; disk_gb: number; users: number };
  traffic: { rx: number; tx: number };
  settings: { publicHost: string };
  events: EventItem[];
  version: string;
};

export default function Overview() {
  const { data, error } = createApiResource<Data>('/api/admin/overview', 20_000);
  const memUsed = () => (data() ? data()!.host.memTotal - data()!.host.memFree : 0);

  return (
    <>
      <div class="flex flex-wrap items-end justify-between gap-3">
        <div>
          <h2 class="text-2xl font-semibold tracking-tight">{t('Overview')}</h2>
          <Show when={data()}>
            {(d) => (
              <p class="text-muted-foreground mt-1 flex flex-wrap items-center gap-x-4 gap-y-1 text-sm">
                <span class="inline-flex items-center gap-1.5">
                  <ServerIcon class="size-3.5 opacity-60" />
                  <span class="font-mono">{d().host.hostname}</span>
                </span>
                <span class="inline-flex items-center gap-1.5">
                  <MonitorIcon class="size-3.5 opacity-60" />
                  {d().host.platform}
                </span>
                <span class="inline-flex items-center gap-1.5">
                  <ClockIcon class="size-3.5 opacity-60" />
                  {t('up {d}', { d: duration(d().host.uptime) })}
                </span>
              </p>
            )}
          </Show>
        </div>
        <A href="/admin/users?new=1" class={buttonVariants()}>
          <UserPlusIcon data-icon="inline-start" /> {t('New user')}
        </A>
      </div>

      <LoadError message={data() ? '' : error()} />

      <Show
        when={data()}
        fallback={
          <Show when={!error()}>
            <div class="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
              <For each={[1, 2, 3, 4]}>{() => <Skeleton class="h-32 rounded-xl" />}</For>
            </div>
          </Show>
        }
      >
        {(d) => (
          <>
            <Show when={!d().runtime.ok}>
              <Alert variant="destructive">
                <TriangleAlertIcon />
                <AlertDescription>{t('LXD is not reachable: {e}', { e: d().runtime.error || '' })}</AlertDescription>
              </Alert>
            </Show>
            <Show when={!d().settings.publicHost}>
              <Alert>
                <TriangleAlertIcon />
                <AlertDescription>
                  <span>
                    {t("Set the server's public address so users get a working SSH command and can add domains.")}{' '}
                    <A href="/admin/settings" class="text-foreground underline">
                      {t('Open settings')}
                    </A>
                  </span>
                </AlertDescription>
              </Alert>
            </Show>
            <Show when={d().runtime.ok && d().runtime.storageDriver === 'dir'}>
              <Alert>
                <TriangleAlertIcon />
                <AlertDescription>
                  {t('The storage pool uses the “dir” driver, which cannot enforce disk sizes. Use btrfs or ZFS for hard disk limits.')}
                </AlertDescription>
              </Alert>
            </Show>

            <div class="grid gap-4 sm:grid-cols-2 xl:grid-cols-4">
              <Card class="gap-2">
                <CardHeader>
                  <CardDescription class="flex items-center gap-2">
                    <ContainerIcon class="size-4" /> {t('Containers')}
                  </CardDescription>
                </CardHeader>
                <CardContent class="flex flex-col gap-1">
                  <div class="text-3xl font-semibold tabular-nums">{d().counts.total}</div>
                  <p class="text-muted-foreground flex flex-wrap items-center gap-x-3 gap-y-1 text-xs">
                    <span class="inline-flex items-center gap-1.5">
                      <span class="size-1.5 rounded-full bg-emerald-500" />
                      {t('{r} running', { r: d().counts.running || 0 })}
                    </span>
                    <span class="inline-flex items-center gap-1.5">
                      <span class="bg-muted-foreground/50 size-1.5 rounded-full" />
                      {t('{s} stopped', { s: d().counts.stopped || 0 })}
                    </span>
                    <Show when={d().counts.failed}>
                      <span class="inline-flex items-center gap-1.5">
                        <span class="bg-destructive size-1.5 rounded-full" />
                        {t('{f} failed', { f: d().counts.failed })}
                      </span>
                    </Show>
                  </p>
                </CardContent>
              </Card>
              <Card class="gap-2">
                <CardHeader>
                  <CardDescription class="flex items-center gap-2">
                    <CpuIcon class="size-4" /> {t('CPU')}
                  </CardDescription>
                </CardHeader>
                <CardContent class="flex flex-col gap-2">
                  <div class="text-3xl font-semibold tabular-nums">{d().host.load[0]!.toFixed(2)}</div>
                  <div class="text-muted-foreground text-xs">
                    <p>{t('load on {n} cores', { n: d().host.cpus })}</p>
                    <p>{t('{a} vCPU allocated', { a: d().counts.cpu })}</p>
                  </div>
                  <Progress value={Math.min(100, (d().host.load[0]! / d().host.cpus) * 100)} />
                </CardContent>
              </Card>
              <Card class="gap-2">
                <CardHeader>
                  <CardDescription class="flex items-center gap-2">
                    <MemoryStickIcon class="size-4" /> {t('Memory')}
                  </CardDescription>
                </CardHeader>
                <CardContent class="flex flex-col gap-2">
                  <div class="text-3xl font-semibold tabular-nums">{bytes(memUsed())}</div>
                  <div class="text-muted-foreground text-xs">
                    <p>{t('of {t}', { t: bytes(d().host.memTotal) })}</p>
                    <p>{t('{a} allocated', { a: memory(d().counts.memory_mb) })}</p>
                  </div>
                  <Progress value={(memUsed() / d().host.memTotal) * 100} />
                </CardContent>
              </Card>
              <Card class="gap-2">
                <CardHeader>
                  <CardDescription class="flex items-center gap-2">
                    <HardDriveIcon class="size-4" /> {t('Storage pool')}
                  </CardDescription>
                </CardHeader>
                <CardContent class="flex flex-col gap-2">
                  <div class="text-3xl font-semibold tabular-nums">{d().pool ? bytes(d().pool!.used) : '-'}</div>
                  <div class="text-muted-foreground text-xs">
                    <Show when={d().pool} fallback={<p>{t('unknown')}</p>}>
                      {(pool) => (
                        <>
                          <p>{t('of {t}', { t: bytes(pool().total) })}</p>
                          <p>{t('{a} GB allocated', { a: d().counts.disk_gb })}</p>
                        </>
                      )}
                    </Show>
                  </div>
                  <Show when={d().pool && d().pool!.total}>
                    <Progress value={(d().pool!.used / d().pool!.total) * 100} />
                  </Show>
                </CardContent>
              </Card>
            </div>

            <div class="grid gap-5 lg:grid-cols-2">
              <Card>
                <CardHeader>
                  <CardTitle class="flex items-center gap-2">
                    <ServerIcon class="size-4" /> {t('Runtime')}
                  </CardTitle>
                </CardHeader>
                <CardContent>
                  <dl class="grid grid-cols-[auto_1fr] gap-x-6 gap-y-2 text-sm">
                    <dt class="text-muted-foreground">{t('Engine')}</dt>
                    <dd>
                      <Show when={d().runtime.ok} fallback={<span class="text-destructive">{t('unavailable')}</span>}>
                        {d().runtime.server} {d().runtime.version}
                      </Show>
                    </dd>
                    <dt class="text-muted-foreground">{t('Storage driver')}</dt>
                    <dd class="font-mono">{d().runtime.storageDriver || '-'}</dd>
                    <dt class="text-muted-foreground">{t('LXD project')}</dt>
                    <dd class="font-mono">{d().project}</dd>
                    <dt class="text-muted-foreground">{t('Bridge')}</dt>
                    <dd class="font-mono">{d().network}</dd>
                    <dt class="text-muted-foreground">{t('Public address')}</dt>
                    <dd class="font-mono">{d().settings.publicHost || '-'}</dd>
                    <dt class="text-muted-foreground">{t('Users')}</dt>
                    <dd>{d().counts.users}</dd>
                    <dt class="text-muted-foreground">{t('Traffic this month')}</dt>
                    <dd>
                      <InOut down={bytes(d().traffic.rx)} up={bytes(d().traffic.tx)} />
                    </dd>
                    <dt class="text-muted-foreground">{t('Version')}</dt>
                    <dd class="font-mono">Boukarou {d().version}</dd>
                  </dl>
                </CardContent>
              </Card>
              <Card class="gap-0 pb-0">
                <CardHeader class="pb-4">
                  <CardTitle class="flex items-center gap-2">
                    <ActivityIcon class="size-4" /> {t('Recent activity')}
                  </CardTitle>
                  <CardAction>
                    <A href="/admin/activity" class={buttonVariants({ variant: 'ghost', size: 'sm' })}>
                      {t('All activity')} <ChevronRightIcon data-icon="inline-end" />
                    </A>
                  </CardAction>
                </CardHeader>
                <CardContent class="border-t px-0">
                  <EventList events={d().events.slice(0, 8)} showUser />
                </CardContent>
              </Card>
            </div>
          </>
        )}
      </Show>
    </>
  );
}
