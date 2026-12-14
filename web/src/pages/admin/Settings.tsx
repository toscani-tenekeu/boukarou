import { GlobeIcon, HardDriveIcon, SaveIcon, UsersIcon } from 'lucide-solid';
import { createEffect, createMemo, createSignal, For, on, Show } from 'solid-js';
import { LimitsEditor } from '@/components/app/LimitsEditor';
import { OsLogo } from '@/components/app/OsLogo';
import { LoadError } from '@/components/LoadError';
import { Button } from '@/components/ui/button';
import { Card, CardAction, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card';
import { Checkbox } from '@/components/ui/checkbox';
import { Field, FieldDescription, FieldError, FieldLabel } from '@/components/ui/field';
import { Input } from '@/components/ui/input';
import { Skeleton, Spinner } from '@/components/ui/misc';
import { toast } from '@/components/ui/sonner';
import { messageOf, put } from '@/lib/api';
import { t } from '@/lib/i18n';
import { LIMIT_FIELDS, toDraft, type LimitDraft } from '@/lib/limits';
import { createApiResource } from '@/lib/resource';
import type { Image, Limits } from '@/lib/types';

const digits = (v: string) => v.replace(/\D/g, '');

export default function Settings() {
  const { data, error, reload } = createApiResource<{ settings: Record<string, string>; images: Image[] }>('/api/admin/settings');

  const [publicHost, setPublicHost] = createSignal('');
  const [portStart, setPortStart] = createSignal('');
  const [portEnd, setPortEnd] = createSignal('');
  const [acme, setAcme] = createSignal('');
  const [defaults, setDefaults] = createSignal<LimitDraft | null>(null);
  const [disabled, setDisabled] = createSignal(new Set<string>());
  const [busy, setBusy] = createSignal(false);
  const [formError, setFormError] = createSignal('');

  createEffect(
    on(data, (d) => {
      if (!d) return;
      const s = d.settings;
      setPublicHost(s.public_host ?? '');
      setPortStart(s.ssh_port_start ?? '');
      setPortEnd(s.ssh_port_end ?? '');
      setAcme(s.acme_email ?? '');
      setDefaults(
        toDraft(
          Object.fromEntries(
            LIMIT_FIELDS.map((f) => [f.key, s[`default_${f.key}`] === '' ? null : Number(s[`default_${f.key}`])]),
          ) as Partial<Limits>,
        ),
      );
      setDisabled(new Set<string>(JSON.parse(s.disabled_images || '[]')));
    }),
  );

  const families = createMemo(() => {
    const map = new Map<string, Image[]>();
    for (const i of data()?.images ?? []) map.set(i.family, [...(map.get(i.family) ?? []), i]);
    return [...map.entries()];
  });

  function toggle(id: string, on: boolean) {
    const next = new Set(disabled());
    if (on) next.delete(id);
    else next.add(id);
    setDisabled(next);
  }

  async function save() {
    setBusy(true);
    setFormError('');
    try {
      const body: Record<string, string> = {
        public_host: publicHost().trim(),
        ssh_port_start: portStart(),
        ssh_port_end: portEnd(),
        acme_email: acme().trim(),
        disabled_images: JSON.stringify([...disabled()]),
      };
      for (const f of LIMIT_FIELDS) body[`default_${f.key}`] = defaults()![f.key];
      await put('/api/admin/settings', body);
      toast.success(t('Settings saved'));
      await reload();
    } catch (failure) {
      setFormError(messageOf(failure));
    }
    setBusy(false);
  }

  const digitsInto = (set: (v: string) => void) => (v: string) => {
    const clean = digits(v);
    set(clean);
    return clean;
  };

  return (
    <>
      <div class="flex flex-wrap items-end justify-between gap-3">
        <div>
          <h2 class="text-2xl font-semibold tracking-tight">{t('Settings')}</h2>
          <p class="text-muted-foreground text-sm">{t('How this server is reached, and what new users get by default.')}</p>
        </div>
        <Button disabled={busy() || !data()} onClick={save}>
          <Show when={busy()} fallback={<SaveIcon data-icon="inline-start" />}>
            <Spinner data-icon="inline-start" />
          </Show>{' '}
          {t('Save settings')}
        </Button>
      </div>
      <LoadError message={error()} />
      <Show when={formError()}>
        <FieldError>{formError()}</FieldError>
      </Show>

      <Show
        when={data() && defaults() ? data() : null}
        fallback={
          <Show when={!error()}>
            <Skeleton class="h-96 rounded-xl" />
          </Show>
        }
      >
        {(d) => (
          <div class="flex max-w-4xl flex-col gap-5">
            <Card>
              <CardHeader>
                <CardTitle class="flex items-center gap-2">
                  <GlobeIcon class="size-4" /> {t('Network access')}
                </CardTitle>
                <CardDescription>{t('Each container gets one host port forwarded to its SSH server.')}</CardDescription>
              </CardHeader>
              <CardContent class="flex flex-col gap-4">
                <div class="grid gap-4 sm:grid-cols-2">
                  <Field>
                    <FieldLabel for="s-host">{t('Public address')}</FieldLabel>
                    <Input id="s-host" value={publicHost()} onValue={setPublicHost} class="font-mono" placeholder="203.0.113.10" />
                    <FieldDescription>{t('IP or host name users connect to. Domains must point here.')}</FieldDescription>
                  </Field>
                  <Field>
                    <FieldLabel>{t('SSH port range')}</FieldLabel>
                    <div class="flex gap-2">
                      <Input aria-label={t('First port')} class="font-mono" inputmode="numeric" value={portStart()} onValue={digitsInto(setPortStart)} />
                      <Input aria-label={t('Last port')} class="font-mono" inputmode="numeric" value={portEnd()} onValue={digitsInto(setPortEnd)} />
                    </div>
                    <FieldDescription>{t('Open this range in your firewall or cloud provider.')}</FieldDescription>
                  </Field>
                </div>
                <Field>
                  <FieldLabel for="s-acme">{t("Let's Encrypt email")}</FieldLabel>
                  <Input id="s-acme" value={acme()} onValue={setAcme} type="email" />
                  <FieldDescription>{t('Optional. Receives certificate expiry notices for custom domains.')}</FieldDescription>
                </Field>
              </CardContent>
            </Card>

            <Card>
              <CardHeader>
                <CardTitle class="flex items-center gap-2">
                  <UsersIcon class="size-4" /> {t('Default limits for new users')}
                </CardTitle>
                <CardDescription>{t('Applied when you create a user. You can change them per user afterwards.')}</CardDescription>
              </CardHeader>
              <CardContent>
                <LimitsEditor value={defaults()!} onChange={setDefaults} />
              </CardContent>
            </Card>

            <Card>
              <CardHeader>
                <CardTitle class="flex items-center gap-2">
                  <HardDriveIcon class="size-4" /> {t('Operating systems')}
                </CardTitle>
                <CardDescription>{t("Uncheck the systems you don't want users to install.")}</CardDescription>
                <CardAction class="text-muted-foreground font-mono text-sm">
                  {d().images.length - disabled().size} / {d().images.length}
                </CardAction>
              </CardHeader>
              <CardContent class="grid gap-4 sm:grid-cols-2">
                <For each={families()}>
                  {([family, list]) => (
                    <div class="flex items-start gap-3">
                      <OsLogo family={family} />
                      <div>
                        <div class="mb-1 text-sm font-medium">{list[0]!.name}</div>
                        <div class="flex flex-wrap gap-x-4 gap-y-1.5">
                          <For each={list}>
                            {(i) => (
                              <label class="flex items-center gap-1.5 text-sm">
                                <Checkbox checked={!disabled().has(i.id)} onChange={(v) => toggle(i.id, v)} />
                                {i.version}
                              </label>
                            )}
                          </For>
                        </div>
                      </div>
                    </div>
                  )}
                </For>
              </CardContent>
            </Card>
          </div>
        )}
      </Show>
    </>
  );
}
