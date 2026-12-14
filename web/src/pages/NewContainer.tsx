import { useNavigate } from '@solidjs/router';
import { CpuIcon, HardDriveIcon, KeyRoundIcon, PlusIcon, ShuffleIcon, TagIcon } from 'lucide-solid';
import { createEffect, createMemo, createSignal, For, on, Show } from 'solid-js';
import { createStore } from 'solid-js/store';
import { OsLogo } from '@/components/app/OsLogo';
import { Specs } from '@/components/app/Specs';
import { LoadError } from '@/components/LoadError';
import { Alert, AlertDescription } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import { Card, CardAction, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card';
import { Field, FieldDescription, FieldLabel } from '@/components/ui/field';
import { Input, Textarea } from '@/components/ui/input';
import { Skeleton, Spinner } from '@/components/ui/misc';
import { messageOf, post } from '@/lib/api';
import { memory } from '@/lib/format';
import { t } from '@/lib/i18n';
import { createApiResource } from '@/lib/resource';
import type { Image, Instance, Limits, Usage } from '@/lib/types';

type Overview = { usage: Usage; limits: Limits; diskQuotaEnforced: boolean; host: { cpus: number; memoryMb: number } };

const WORDS = ['baobab', 'okapi', 'mango', 'kola', 'safou', 'ndole', 'ebene', 'iroko', 'sanaga', 'wouri', 'manengouba', 'bamenda', 'kribi', 'limbe'];
const suggestName = () => `${WORDS[Math.floor(Math.random() * WORDS.length)]}-${Math.floor(100 + Math.random() * 900)}`;
const PRESETS = [
  { label: 'Small', cpu: 1, mem: 1024, disk: 10 },
  { label: 'Medium', cpu: 2, mem: 4096, disk: 40 },
  { label: 'Large', cpu: 4, mem: 8192, disk: 80 },
];

const fit = (want: number, max: number | null, min: number) => Math.max(min, max == null ? want : Math.min(want, max));
const clampInt = (value: string | number, min: number, max: number | null) => {
  const n = Math.round(Number(value) || min);
  return Math.max(min, max == null ? n : Math.min(n, max));
};

export default function NewContainer() {
  const navigate = useNavigate();
  const overview = createApiResource<Overview>('/api/overview');
  const images = createApiResource<{ images: Image[] }>('/api/images');

  const [name, setName] = createSignal(suggestName());
  const [imageId, setImageId] = createSignal('');
  const [cpu, setCpu] = createSignal(1);
  const [mem, setMem] = createSignal(1024);
  const [disk, setDisk] = createSignal(10);
  const [sshKey, setSshKey] = createSignal('');
  const [showKey, setShowKey] = createSignal(false);
  const [error, setError] = createSignal('');
  const [busy, setBusy] = createSignal(false);
  const [familyPick, setFamilyPick] = createStore<Record<string, string>>({});

  const remaining = createMemo(() => {
    const o = overview.data();
    if (!o) return { cpu: null, mem: null, disk: null };
    const left = (max: number | null, used: number) => (max == null ? null : Math.max(0, max - used));
    return { cpu: left(o.limits.max_cpu, o.usage.cpu), mem: left(o.limits.max_memory_mb, o.usage.memoryMb), disk: left(o.limits.max_disk_gb, o.usage.diskGb) };
  });

  const families = createMemo(() => {
    const map = new Map<string, Image[]>();
    for (const i of images.data()?.images ?? []) map.set(i.family, [...(map.get(i.family) ?? []), i]);
    return [...map.entries()];
  });

  function applyPreset(p: (typeof PRESETS)[number]) {
    setCpu(fit(p.cpu, remaining().cpu, 1));
    setMem(fit(p.mem, remaining().mem, 128));
    setDisk(fit(p.disk, remaining().disk, 1));
  }

  createEffect(
    on([images.data, overview.data], ([imgs, o]) => {
      if (imgs && !imageId()) setImageId(imgs.images.find((i) => i.id === 'ubuntu-24.04')?.id ?? imgs.images[0]?.id ?? '');
      if (o) applyPreset(PRESETS[0]!);
    }),
  );

  const full = () => {
    const o = overview.data();
    return !!o && o.limits.max_instances != null && o.usage.instances >= o.limits.max_instances;
  };
  const noRoom = () => (remaining().cpu ?? 1) < 1 || (remaining().mem ?? 128) < 128 || (remaining().disk ?? 1) < 1;
  const nameOk = () => /^[a-z][a-z0-9-]{1,30}[a-z0-9]$/.test(name());
  const selected = () => images.data()?.images.find((i) => i.id === imageId());

  function pickFamily(family: string, list: Image[]) {
    setImageId(list.find((i) => i.id === familyPick[family])?.id ?? list[0]!.id);
  }

  async function create(e: Event) {
    e.preventDefault();
    setBusy(true);
    setError('');
    try {
      const r = await post<{ instance: Instance }>('/api/instances', {
        name: name(),
        imageId: imageId(),
        cpu: cpu(),
        memoryMb: mem(),
        diskGb: disk(),
        sshKey: sshKey().trim() || undefined,
      });
      navigate(`/c/${r.instance.id}`);
    } catch (failure) {
      setError(messageOf(failure));
      setBusy(false);
    }
  }

  return (
    <>
      <div>
        <h2 class="text-2xl font-semibold tracking-tight">{t('New container')}</h2>
        <p class="text-muted-foreground text-sm">{t('Pick a system and the resources it needs. You can resize it later.')}</p>
      </div>

      <LoadError message={overview.error() || images.error()} />

      <Show
        when={overview.data() && images.data() ? overview.data() : null}
        fallback={
          <Show when={!overview.error()}>
            <Skeleton class="h-96 rounded-xl" />
          </Show>
        }
      >
        {(o) => (
          <>
            <Show when={full() || noRoom()}>
              <Alert variant="destructive">
                <AlertDescription>
                  {full()
                    ? t('You have reached your container limit. Delete a container or ask your administrator for more.')
                    : t('Your resource limits are fully used. Resize or delete a container, or ask your administrator for more.')}
                </AlertDescription>
              </Alert>
            </Show>

            <form class="grid items-start gap-5 lg:grid-cols-[minmax(0,1fr)_300px]" onSubmit={create}>
              <div class="flex min-w-0 flex-col gap-5">
                <Card>
                  <CardHeader>
                    <CardTitle class="flex items-center gap-2">
                      <TagIcon class="size-4" /> {t('Name')}
                    </CardTitle>
                  </CardHeader>
                  <CardContent>
                    <Field data-invalid={!nameOk() || undefined}>
                      <FieldLabel for="name">{t('Container name')}</FieldLabel>
                      <div class="flex gap-2">
                        <Input
                          id="name"
                          value={name()}
                          class="font-mono"
                          maxlength={32}
                          spellcheck={false}
                          autocomplete="off"
                          onValue={(v) => setName(v.toLowerCase())}
                        />
                        <Button type="button" variant="outline" onClick={() => setName(suggestName())}>
                          <ShuffleIcon data-icon="inline-start" /> {t('Suggest')}
                        </Button>
                      </div>
                      <FieldDescription>{t('Lowercase letters, digits and hyphens. Also used as the hostname.')}</FieldDescription>
                    </Field>
                  </CardContent>
                </Card>

                <Card>
                  <CardHeader>
                    <CardTitle class="flex items-center gap-2">
                      <HardDriveIcon class="size-4" /> {t('Operating system')}
                    </CardTitle>
                  </CardHeader>
                  <CardContent>
                    <div class="grid grid-cols-[repeat(auto-fill,minmax(170px,1fr))] gap-2">
                      <For each={families()}>
                        {([family, list]) => {
                          const active = () => list.some((i) => i.id === imageId());
                          return (
                            <div
                              role="button"
                              tabIndex={0}
                              class="hover:border-primary/40 flex cursor-pointer items-center gap-3 rounded-lg border p-2.5 transition-colors"
                              classList={{ 'border-primary ring-primary/20 bg-primary/5 ring-2': active() }}
                              aria-pressed={active()}
                              onClick={() => pickFamily(family, list)}
                              onKeyDown={(e) => {
                                if (e.key === 'Enter' || e.key === ' ') {
                                  e.preventDefault();
                                  pickFamily(family, list);
                                }
                              }}
                            >
                              <OsLogo family={family} />
                              <div class="min-w-0 flex-1">
                                <div class="truncate text-sm font-medium">{list[0]!.name}</div>
                                <Show when={list.length > 1} fallback={<div class="text-muted-foreground text-xs">{list[0]!.version}</div>}>
                                  <select
                                    class="text-muted-foreground w-full truncate bg-transparent text-xs outline-none"
                                    aria-label={t('{x} version', { x: list[0]!.name })}
                                    value={list.find((i) => i.id === imageId())?.id ?? familyPick[family] ?? list[0]!.id}
                                    onClick={(e) => e.stopPropagation()}
                                    onKeyDown={(e) => e.stopPropagation()}
                                    onChange={(e) => {
                                      const v = e.currentTarget.value;
                                      setFamilyPick(family, v);
                                      setImageId(v);
                                    }}
                                  >
                                    <For each={list}>{(i) => <option value={i.id}>{i.version}</option>}</For>
                                  </select>
                                </Show>
                              </div>
                            </div>
                          );
                        }}
                      </For>
                    </div>
                  </CardContent>
                </Card>

                <Card>
                  <CardHeader>
                    <CardTitle class="flex items-center gap-2">
                      <CpuIcon class="size-4" /> {t('Resources')}
                    </CardTitle>
                    <CardDescription>{t('Only what you allocate counts against your limits.')}</CardDescription>
                  </CardHeader>
                  <CardContent class="flex flex-col gap-5">
                    <div class="grid gap-2 sm:grid-cols-3">
                      <For each={PRESETS}>
                        {(p) => (
                          <button type="button" class="hover:border-primary/40 rounded-lg border p-3 text-left transition-colors" onClick={() => applyPreset(p)}>
                            <div class="text-sm font-medium">{t(p.label)}</div>
                            <Specs class="text-muted-foreground mt-1 text-xs" cpu={p.cpu} memoryMb={p.mem} diskGb={p.disk} />
                          </button>
                        )}
                      </For>
                    </div>
                    <div class="grid gap-4 sm:grid-cols-3">
                      <Field>
                        <FieldLabel for="cpu">{t('vCPU')}</FieldLabel>
                        <Input
                          id="cpu"
                          type="number"
                          min="1"
                          max={remaining().cpu ?? o().host.cpus}
                          class="font-mono"
                          value={cpu()}
                          onValue={(v) => void setCpu(clampInt(v, 1, remaining().cpu ?? o().host.cpus))}
                        />
                        <FieldDescription>
                          {remaining().cpu == null ? t('Host has {n} cores', { n: o().host.cpus }) : t('{n} available', { n: remaining().cpu! })}
                        </FieldDescription>
                      </Field>
                      <Field>
                        <FieldLabel for="mem">{t('Memory (MB)')}</FieldLabel>
                        <Input
                          id="mem"
                          type="number"
                          min="128"
                          step="256"
                          class="font-mono"
                          value={mem()}
                          onValue={(v) => void setMem(clampInt(v, 128, remaining().mem))}
                        />
                        <FieldDescription>
                          {remaining().mem == null ? t('Host has {n}', { n: memory(o().host.memoryMb) }) : t('{n} available', { n: memory(remaining().mem!) })}
                        </FieldDescription>
                      </Field>
                      <Field>
                        <FieldLabel for="disk">{t('Disk (GB)')}</FieldLabel>
                        <Input
                          id="disk"
                          type="number"
                          min="1"
                          step="5"
                          class="font-mono"
                          value={disk()}
                          onValue={(v) => void setDisk(clampInt(v, 1, remaining().disk))}
                        />
                        <FieldDescription>{remaining().disk == null ? t('No limit') : t('{n} GB available', { n: remaining().disk! })}</FieldDescription>
                      </Field>
                    </div>
                    <Show when={!o().diskQuotaEnforced}>
                      <p class="text-muted-foreground text-sm">{t("This server's storage does not enforce disk sizes. The size is recorded but not applied.")}</p>
                    </Show>
                  </CardContent>
                </Card>

                <Card>
                  <CardHeader>
                    <CardTitle class="flex items-center gap-2">
                      <KeyRoundIcon class="size-4" /> {t('SSH key')}
                      <span class="text-muted-foreground font-normal">· {t('optional')}</span>
                    </CardTitle>
                    <CardDescription>{t('A root password is always generated. Add a public key to sign in without it.')}</CardDescription>
                    <Show when={!showKey()}>
                      <CardAction>
                        <Button type="button" variant="outline" size="sm" onClick={() => setShowKey(true)}>
                          {t('Add key')}
                        </Button>
                      </CardAction>
                    </Show>
                  </CardHeader>
                  <Show when={showKey()}>
                    <CardContent>
                      <Textarea
                        value={sshKey()}
                        onValue={setSshKey}
                        class="font-mono text-xs"
                        rows={3}
                        placeholder="ssh-ed25519 AAAA… you@laptop"
                        spellcheck={false}
                      />
                    </CardContent>
                  </Show>
                </Card>
              </div>

              <Card class="lg:sticky lg:top-20">
                <CardHeader>
                  <CardTitle>{t('Summary')}</CardTitle>
                </CardHeader>
                <CardContent class="flex flex-col gap-4">
                  <dl class="grid grid-cols-[auto_1fr] gap-x-4 gap-y-2 text-sm">
                    <dt class="text-muted-foreground">{t('Name')}</dt>
                    <dd class="truncate text-right font-mono">{name() || '-'}</dd>
                    <dt class="text-muted-foreground">{t('System')}</dt>
                    <dd class="text-right">{selected() ? `${selected()!.name} ${selected()!.version}` : '-'}</dd>
                    <dt class="text-muted-foreground">{t('vCPU')}</dt>
                    <dd class="text-right font-mono">{cpu()}</dd>
                    <dt class="text-muted-foreground">{t('Memory')}</dt>
                    <dd class="text-right font-mono">{memory(mem())}</dd>
                    <dt class="text-muted-foreground">{t('Disk')}</dt>
                    <dd class="text-right font-mono">{disk()} GB</dd>
                    <dt class="text-muted-foreground">{t('Access')}</dt>
                    <dd class="text-right">{sshKey().trim() ? t('Password + key') : t('Password')}</dd>
                  </dl>
                  <Show when={error()}>
                    <p class="text-destructive text-sm">{error()}</p>
                  </Show>
                  <Button type="submit" class="w-full" disabled={busy() || !nameOk() || !imageId() || full() || noRoom()}>
                    <Show when={busy()} fallback={<PlusIcon data-icon="inline-start" />}>
                      <Spinner data-icon="inline-start" />
                    </Show>
                    {t('Create container')}
                  </Button>
                  <p class="text-muted-foreground text-xs">{t('The first container from a system takes longer while the image downloads.')}</p>
                </CardContent>
              </Card>
            </form>
          </>
        )}
      </Show>
    </>
  );
}
