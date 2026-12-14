import { A, useNavigate, useParams } from '@solidjs/router';
import {
  ActivityIcon, ChevronRightIcon, CircleCheckIcon, ExpandIcon, GaugeIcon, GlobeIcon, HistoryIcon, LoaderCircleIcon,
  PlayIcon, RotateCcwIcon, RotateCwIcon, SettingsIcon, SnowflakeIcon, SquareIcon, SquareTerminalIcon, SunIcon, Trash2Icon,
} from 'lucide-solid';
import { createEffect, createMemo, createSignal, For, Match, Show, Switch, type Component, type JSX } from 'solid-js';
import { Dynamic } from 'solid-js/web';
import { ConfirmDialog } from '@/components/app/ConfirmDialog';
import { InstanceStatus } from '@/components/app/InstanceStatus';
import { OsLogo } from '@/components/app/OsLogo';
import { SecretDialog } from '@/components/app/SecretDialog';
import { Specs } from '@/components/app/Specs';
import { LoadError } from '@/components/LoadError';
import { Alert, AlertDescription } from '@/components/ui/alert';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card';
import { Skeleton, Spinner } from '@/components/ui/misc';
import { toast } from '@/components/ui/sonner';
import { Tabs, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { del, messageOf, post } from '@/lib/api';
import { ago } from '@/lib/format';
import { t } from '@/lib/i18n';
import { createApiResource } from '@/lib/resource';
import { user } from '@/lib/session';
import type { Detail, Instance } from '@/lib/types';
import { ActivityTab } from './container/ActivityTab';
import { ConsoleTab } from './container/ConsoleTab';
import { DomainsTab } from './container/DomainsTab';
import { OverviewTab } from './container/OverviewTab';
import { ResizeTab } from './container/ResizeTab';
import { SettingsTab } from './container/SettingsTab';
import { SnapshotsTab } from './container/SnapshotsTab';

const STEPS: [string, string][] = [
  ['queued', 'Waiting in queue'],
  ['image', 'Downloading and unpacking the image'],
  ['configure', 'Applying resources and network'],
  ['start', 'Booting'],
  ['network', 'Waiting for the network'],
  ['ssh', 'Installing and configuring SSH'],
  ['credentials', 'Setting the root password'],
];

const TABS: { key: string; label: string; icon: Component }[] = [
  { key: 'overview', label: 'Overview', icon: GaugeIcon },
  { key: 'console', label: 'Console', icon: SquareTerminalIcon },
  { key: 'snapshots', label: 'Snapshots', icon: HistoryIcon },
  { key: 'domains', label: 'Domains', icon: GlobeIcon },
  { key: 'resize', label: 'Resize', icon: ExpandIcon },
  { key: 'settings', label: 'Settings', icon: SettingsIcon },
  { key: 'activity', label: 'Activity', icon: ActivityIcon },
];

const transitional = (i?: Instance) => !!i && (['creating', 'reinstalling', 'deleting'].includes(i.status) || !!i.busy);

export default function Container() {
  const params = useParams();
  const navigate = useNavigate();
  const id = () => String(params.id);
  const tab = () => String(params.tab || 'overview');

  const { data, error, reload } = createApiResource<Detail>(
    () => `/api/instances/${id()}`,
    (d) => (transitional(d?.instance) ? 2500 : 10_000),
  );

  const inst = () => data()?.instance;
  const mine = () => !!inst() && inst()!.userId === user()?.id;
  const status = () => inst()?.status ?? 'unknown';
  const [pending, setPending] = createSignal<string | null>(null);
  const busy = () => transitional(inst()) || !!pending();
  const ready = () => !['creating', 'deleting'].includes(status());

  const [password, setPassword] = createSignal<string | null>(null);
  const [confirmDelete, setConfirmDelete] = createSignal(false);
  let asked = false;

  // Reveal the generated root password exactly once, to the owner.
  createEffect(() => {
    const i = inst();
    if (i?.status === 'reinstalling') asked = false;
    if (!i || !mine() || !i.passwordPending || i.status !== 'running' || asked) return;
    asked = true;
    post<{ password: string | null }>(`/api/instances/${i.id}/initial-password`)
      .then((r) => {
        if (r.password) setPassword(r.password);
      })
      .catch(() => undefined);
  });

  async function action(name: string) {
    setPending(name);
    try {
      await post(`/api/instances/${id()}/actions`, { action: name });
      await reload();
    } catch (failure) {
      toast.error(messageOf(failure));
    }
    setPending(null);
  }

  async function retry() {
    try {
      await post(`/api/instances/${id()}/retry`);
      await reload();
    } catch (failure) {
      toast.error(messageOf(failure));
    }
  }

  async function remove() {
    const name = inst()!.name;
    await del(`/api/instances/${id()}`, { confirm: name });
    toast.success(t('{n} deleted', { n: name }));
    navigate('/');
  }

  const steps = createMemo(() => (status() === 'reinstalling' ? STEPS.filter(([k]) => k !== 'queued' && k !== 'configure') : STEPS));
  const stepIndex = () => Math.max(0, steps().findIndex(([k]) => k === inst()?.progress));

  const goTab = (key: string) => navigate(key === 'overview' ? `/c/${id()}` : `/c/${id()}/${key}`, { replace: true });

  /** A button that shows a spinner while its own action runs. */
  const ActionButton = (props: { name: string; icon: typeof PlayIcon; label: string; variant?: 'outline'; title?: string }): JSX.Element => (
    <Button variant={props.variant} disabled={busy()} title={props.title} onClick={() => action(props.name)}>
      <Show when={pending() === props.name} fallback={<Dynamic component={props.icon} data-icon="inline-start" />}>
        <Spinner data-icon="inline-start" />
      </Show>{' '}
      {props.label}
    </Button>
  );

  return (
    <>
      <LoadError message={data() ? '' : error()} />
      <Show
        when={data() && inst() ? data() : null}
        fallback={
          <Show when={!error()}>
            <Skeleton class="h-16 rounded-xl" />
            <Skeleton class="h-80 rounded-xl" />
          </Show>
        }
      >
        {(d) => {
          const i = () => d().instance;
          return (
            <>
              <nav class="text-muted-foreground flex items-center gap-1 text-sm">
                <A href={user()?.role === 'admin' && !mine() ? '/admin/containers' : '/'} class="hover:text-foreground">
                  {t('Containers')}
                </A>
                <ChevronRightIcon class="size-3.5" />
                <span class="text-foreground font-mono">{i().name}</span>
              </nav>

              <div class="flex flex-wrap items-center gap-4">
                <OsLogo family={i().image.family} size="lg" />
                <div class="min-w-0 flex-1">
                  <h2 class="truncate font-mono text-2xl font-semibold tracking-tight">{i().name}</h2>
                  <div class="text-muted-foreground mt-1.5 flex flex-wrap items-center gap-x-4 gap-y-1 text-sm">
                    <InstanceStatus status={status()} busy={i().busy} />
                    <span>
                      {i().image.name} {i().image.version}
                    </span>
                    <Specs cpu={i().cpu} memoryMb={i().memoryMb} diskGb={i().diskGb} />
                    <Show when={i().owner && !mine()}>
                      <span>
                        {t('Owner')}:{' '}
                        <A href={`/admin/users/${i().owner!.id}`} class="text-foreground font-mono hover:underline">
                          {i().owner!.username}
                        </A>
                      </span>
                    </Show>
                    <Show when={i().trafficBlocked}>
                      <Badge variant="destructive">{t('Traffic limited')}</Badge>
                    </Show>
                  </div>
                </div>
                <Show when={ready() && status() !== 'failed'}>
                  <div class="flex flex-wrap gap-2">
                    <Show when={status() === 'stopped'}>
                      <ActionButton name="start" icon={PlayIcon} label={t('Start')} />
                    </Show>
                    <Show when={status() === 'frozen'}>
                      <ActionButton name="unfreeze" icon={SunIcon} label={t('Unfreeze')} />
                    </Show>
                    <Show when={status() === 'running'}>
                      <Button variant="outline" onClick={() => goTab('console')}>
                        <SquareTerminalIcon data-icon="inline-start" /> {t('Console')}
                      </Button>
                      <ActionButton name="restart" icon={RotateCwIcon} label={t('Restart')} variant="outline" />
                      <ActionButton
                        name="freeze"
                        icon={SnowflakeIcon}
                        label={t('Freeze')}
                        variant="outline"
                        title={t('Pause every process without shutting down')}
                      />
                    </Show>
                    <Show when={status() === 'running' || status() === 'frozen'}>
                      <ActionButton name="stop" icon={SquareIcon} label={t('Stop')} variant="outline" />
                    </Show>
                  </div>
                </Show>
              </div>

              <Show when={status() === 'creating' || status() === 'reinstalling'}>
                <Card>
                  <CardHeader>
                    <CardTitle>{status() === 'reinstalling' ? t('Reinstalling {n}', { n: i().name }) : t('Creating {n}', { n: i().name })}</CardTitle>
                    <CardDescription>{t('You can leave this page. The container keeps building in the background.')}</CardDescription>
                  </CardHeader>
                  <CardContent>
                    <ol class="flex flex-col gap-2.5">
                      <For each={steps()}>
                        {([, label], index) => (
                          <li class="flex items-center gap-2.5 text-sm" classList={{ 'text-muted-foreground': index() > stepIndex() }}>
                            <Switch fallback={<span class="size-4 rounded-full border" />}>
                              <Match when={index() < stepIndex()}>
                                <CircleCheckIcon class="size-4 text-emerald-500" />
                              </Match>
                              <Match when={index() === stepIndex()}>
                                <LoaderCircleIcon class="text-primary size-4 animate-spin" />
                              </Match>
                            </Switch>
                            <span classList={{ 'font-medium': index() === stepIndex() }}>{t(label)}</span>
                          </li>
                        )}
                      </For>
                    </ol>
                  </CardContent>
                </Card>
              </Show>

              <Show when={status() === 'failed'}>
                <Card class="border-destructive/40">
                  <CardHeader>
                    <CardTitle>{t('Something went wrong')}</CardTitle>
                  </CardHeader>
                  <CardContent class="flex flex-col gap-4">
                    <pre class="bg-destructive/5 text-destructive rounded-md border p-3 font-mono text-xs whitespace-pre-wrap">
                      {i().error || t('Unknown error')}
                    </pre>
                    <div class="flex flex-wrap gap-2">
                      <Button disabled={!!i().busy} onClick={retry}>
                        <RotateCcwIcon data-icon="inline-start" /> {t('Try again')}
                      </Button>
                      <Button variant="outline" onClick={() => goTab('settings')}>
                        <RotateCwIcon data-icon="inline-start" /> {t('Reinstall')}
                      </Button>
                      <Button variant="destructive" onClick={() => setConfirmDelete(true)}>
                        <Trash2Icon data-icon="inline-start" /> {t('Delete')}
                      </Button>
                    </div>
                  </CardContent>
                </Card>
              </Show>

              <Show when={status() === 'deleting'}>
                <Alert>
                  <AlertDescription>{t('Deleting this container…')}</AlertDescription>
                </Alert>
              </Show>

              <Show when={ready() && status() !== 'creating'}>
                <Tabs value={tab()} onChange={goTab}>
                  <div class="-mx-1 overflow-x-auto px-1">
                    <TabsList>
                      <For each={TABS}>
                        {(x) => (
                          <TabsTrigger value={x.key}>
                            <Dynamic component={x.icon} /> {t(x.label)}
                          </TabsTrigger>
                        )}
                      </For>
                    </TabsList>
                  </div>
                </Tabs>
                <Switch>
                  <Match when={tab() === 'overview'}>
                    <OverviewTab d={d()} />
                  </Match>
                  <Match when={tab() === 'console'}>
                    <ConsoleTab inst={i()} />
                  </Match>
                  <Match when={tab() === 'snapshots'}>
                    <SnapshotsTab d={d()} onChanged={reload} />
                  </Match>
                  <Match when={tab() === 'domains'}>
                    <DomainsTab inst={i()} />
                  </Match>
                  <Match when={tab() === 'resize'}>
                    <ResizeTab d={d()} onChanged={reload} />
                  </Match>
                  <Match when={tab() === 'settings'}>
                    <SettingsTab d={d()} onChanged={reload} onPassword={setPassword} />
                  </Match>
                  <Match when={tab() === 'activity'}>
                    <ActivityTab inst={i()} />
                  </Match>
                </Switch>
              </Show>

              <p class="text-muted-foreground text-xs">{t('Created {t}', { t: ago(i().createdAt) })}</p>

              <SecretDialog
                title={t('Root password')}
                description={t('This password is shown only once. Save it in your password manager now.')}
                secret={password()}
                onClose={() => setPassword(null)}
              />
              <ConfirmDialog
                open={confirmDelete()}
                onOpenChange={setConfirmDelete}
                title={t('Delete {n}?', { n: i().name })}
                description={t('The container, its snapshots and its domains are removed for good.')}
                word={i().name}
                action={t('Delete container')}
                destructive
                confirm={remove}
              />
            </>
          );
        }}
      </Show>
    </>
  );
}
