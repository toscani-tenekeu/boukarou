import { ActivityIcon, ChartLineIcon, GlobeIcon, KeyRoundIcon } from 'lucide-solid';
import { createSignal, For, Match, Show, Switch } from 'solid-js';
import { CopyLine } from '@/components/app/CopyLine';
import { InOut } from '@/components/app/InOut';
import { MetricChart } from '@/components/app/MetricChart';
import { Card, CardAction, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card';
import { Progress, Skeleton } from '@/components/ui/misc';
import { ToggleGroup, ToggleGroupItem } from '@/components/ui/toggle-group';
import { bytes, memory, rate } from '@/lib/format';
import { t } from '@/lib/i18n';
import { createApiResource } from '@/lib/resource';
import { sshLine } from '@/lib/ssh';
import type { Detail, Point } from '@/lib/types';

const RANGES: Record<string, number> = { '1h': 3600e3, '6h': 6 * 3600e3, '24h': 24 * 3600e3, '7d': 7 * 24 * 3600e3 };
const pct = (n: number) => `${Math.round(n)}%`;
const size = (n: number) => bytes(n);

export function OverviewTab(props: { d: Detail }) {
  const [range, setRange] = createSignal('1h');
  const inst = () => props.d.instance;
  const metrics = createApiResource<{ points: Point[] }>(() => `/api/instances/${inst().id}/metrics?range=${range()}`, 60_000);
  const points = () => metrics.data()?.points ?? [];
  const last = () => points()[points().length - 1];
  const ssh = () => sshLine(inst());
  const quotaBytes = () => (props.d.traffic.quotaGb != null ? props.d.traffic.quotaGb * 1e9 : null);
  const used = () => props.d.traffic.rx + props.d.traffic.tx;
  const rangeMs = () => RANGES[range()]!;

  return (
    <div class="grid gap-5 md:grid-cols-2">
      <Card>
        <CardHeader>
          <CardTitle class="flex items-center gap-2">
            <KeyRoundIcon class="size-4" /> {t('Connect')}
          </CardTitle>
        </CardHeader>
        <CardContent class="flex flex-col gap-4">
          <Show when={ssh()} fallback={<p class="text-muted-foreground text-sm">{t('SSH is not configured for this container.')}</p>}>
            <CopyLine text={ssh()} />
          </Show>
          <dl class="grid grid-cols-[auto_1fr] gap-x-6 gap-y-2 text-sm">
            <dt class="text-muted-foreground">{t('User')}</dt>
            <dd class="font-mono">root</dd>
            <dt class="text-muted-foreground">{t('SSH port')}</dt>
            <dd class="font-mono">{inst().sshPort ?? '-'}</dd>
            <dt class="text-muted-foreground">{t('Private IPv4')}</dt>
            <dd class="font-mono">{props.d.live?.ipv4 || inst().ipv4 || '-'}</dd>
            <dt class="text-muted-foreground">{t('IPv6')}</dt>
            <dd class="font-mono break-all">{props.d.live?.ipv6 || inst().ipv6 || '-'}</dd>
            <dt class="text-muted-foreground">{t('Sign-in')}</dt>
            <dd>{inst().hasSshKey ? t('Password or SSH key') : t('Password')}</dd>
          </dl>
          <Show when={!inst().sshHost}>
            <p class="text-muted-foreground text-xs">
              {t("The administrator has not set the server's public address, so the command uses this page's address.")}
            </p>
          </Show>
        </CardContent>
      </Card>

      <Card>
        <CardHeader>
          <CardTitle class="flex items-center gap-2">
            <ActivityIcon class="size-4" /> {t('Now')}
          </CardTitle>
        </CardHeader>
        <CardContent>
          <dl class="grid grid-cols-[auto_1fr] gap-x-6 gap-y-2 text-sm">
            <dt class="text-muted-foreground">{t('CPU')}</dt>
            <dd class="font-mono">
              {last() ? `${last()!.cpu}%` : '-'} <span class="text-muted-foreground">{t('of {n} vCPU', { n: inst().cpu })}</span>
            </dd>
            <dt class="text-muted-foreground">{t('Memory')}</dt>
            <dd class="font-mono">
              {props.d.live ? bytes(props.d.live.memUsed) : '-'} <span class="text-muted-foreground">/ {memory(inst().memoryMb)}</span>
            </dd>
            <dt class="text-muted-foreground">{t('Disk used')}</dt>
            <dd class="font-mono">
              {last() ? bytes(last()!.diskUsed) : '-'} <span class="text-muted-foreground">/ {inst().diskGb} GB</span>
            </dd>
            <dt class="text-muted-foreground">{t('Processes')}</dt>
            <dd class="font-mono">{props.d.live?.processes ?? '-'}</dd>
            <dt class="text-muted-foreground">{t('Network')}</dt>
            <dd>
              <InOut down={last() ? rate(last()!.rx) : '-'} up={last() ? rate(last()!.tx) : '-'} />
            </dd>
          </dl>
        </CardContent>
      </Card>

      <Card class="md:col-span-2">
        <CardHeader>
          <CardTitle class="flex items-center gap-2">
            <GlobeIcon class="size-4" /> {t('Traffic this month')}
          </CardTitle>
          <CardDescription>{t('Counted in and out. Resets on the 1st (UTC).')}</CardDescription>
          <CardAction class="font-mono text-sm">
            {bytes(used())} <span class="text-muted-foreground">/ {quotaBytes() == null ? t('unlimited') : bytes(quotaBytes())}</span>
          </CardAction>
        </CardHeader>
        <CardContent class="flex flex-col gap-3">
          <Show when={quotaBytes() != null}>
            <Progress value={Math.min(100, (used() / quotaBytes()!) * 100)} />
          </Show>
          <InOut
            class="text-muted-foreground text-sm"
            down={bytes(props.d.traffic.rx)}
            up={bytes(props.d.traffic.tx)}
            downLabel={t('received')}
            upLabel={t('sent')}
          />
          <Show when={inst().trafficBlocked}>
            <p class="text-destructive text-sm">{t('Quota reached: network is limited until next month.')}</p>
          </Show>
        </CardContent>
      </Card>

      <Card class="md:col-span-2">
        <CardHeader>
          <CardTitle class="flex items-center gap-2">
            <ChartLineIcon class="size-4" /> {t('Usage')}
          </CardTitle>
          <CardAction>
            <ToggleGroup value={range()} onChange={setRange} aria-label={t('Time range')}>
              <For each={Object.keys(RANGES)}>
                {(k) => (
                  <ToggleGroupItem value={k} class="font-mono">
                    {k}
                  </ToggleGroupItem>
                )}
              </For>
            </ToggleGroup>
          </CardAction>
        </CardHeader>
        <CardContent>
          <Switch>
            <Match when={metrics.loading() && !metrics.data()}>
              <div class="grid gap-6 md:grid-cols-2">
                <For each={[1, 2, 3, 4]}>{() => <Skeleton class="h-48" />}</For>
              </div>
            </Match>
            <Match when={points().length < 2}>
              <p class="text-muted-foreground text-sm">
                {t('Metrics appear a couple of minutes after the container starts. They are sampled every minute.')}
              </p>
            </Match>
            <Match when={last()}>
              {(l) => (
                <div class="grid gap-x-8 gap-y-6 md:grid-cols-2">
                  <div>
                    <div class="mb-2 flex items-baseline justify-between text-sm">
                      <h3 class="font-medium">{t('CPU')}</h3>
                      <span class="font-mono">{l().cpu}%</span>
                    </div>
                    <MetricChart data={points()} rangeMs={rangeMs()} max={100} format={pct} series={[{ key: 'cpu', label: 'CPU', color: 'var(--chart-1)' }]} />
                  </div>
                  <div>
                    <div class="mb-2 flex items-baseline justify-between text-sm">
                      <h3 class="font-medium">{t('Memory')}</h3>
                      <span class="font-mono">{bytes(l().memUsed)}</span>
                    </div>
                    <MetricChart
                      data={points()}
                      rangeMs={rangeMs()}
                      max={inst().memoryMb * 1048576}
                      format={size}
                      series={[{ key: 'memUsed', label: 'RAM', color: 'var(--chart-1)' }]}
                    />
                  </div>
                  <div>
                    <div class="mb-2 flex items-baseline justify-between text-sm">
                      <h3 class="font-medium">{t('Network')}</h3>
                    </div>
                    <MetricChart
                      data={points()}
                      rangeMs={rangeMs()}
                      format={rate}
                      series={[
                        { key: 'rx', label: t('in'), color: 'var(--chart-1)' },
                        { key: 'tx', label: t('out'), color: 'var(--chart-2)' },
                      ]}
                    />
                  </div>
                  <div>
                    <div class="mb-2 flex items-baseline justify-between text-sm">
                      <h3 class="font-medium">{t('Disk')}</h3>
                      <span class="font-mono">{bytes(l().diskUsed)}</span>
                    </div>
                    <MetricChart
                      data={points()}
                      rangeMs={rangeMs()}
                      max={inst().diskGb * 1e9}
                      format={size}
                      series={[{ key: 'diskUsed', label: t('Disk'), color: 'var(--chart-2)' }]}
                    />
                  </div>
                </div>
              )}
            </Match>
          </Switch>
        </CardContent>
      </Card>
    </div>
  );
}
