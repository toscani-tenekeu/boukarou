import { ExternalLinkIcon, GlobeIcon, PlusIcon, Trash2Icon } from 'lucide-solid';
import { createSignal, For, Show } from 'solid-js';
import { ConfirmDialog } from '@/components/app/ConfirmDialog';
import { Alert, AlertDescription } from '@/components/ui/alert';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card';
import { Field, FieldError, FieldLabel } from '@/components/ui/field';
import { Input } from '@/components/ui/input';
import { Skeleton, Spinner } from '@/components/ui/misc';
import { toast } from '@/components/ui/sonner';
import { del, messageOf, post } from '@/lib/api';
import { t } from '@/lib/i18n';
import { createApiResource } from '@/lib/resource';
import type { Domain, Instance } from '@/lib/types';

type Resp = { available: boolean; reason: string | null; publicHost: string | null; domains: Domain[] };

const statusLabel = (s: string) =>
  s === 'active' ? t('HTTPS active') : s === 'failed' ? t('Failed') : s === 'deleting' ? t('Removing') : t('Issuing certificate');

export function DomainsTab(props: { inst: Instance }) {
  const { data, reload } = createApiResource<Resp>(
    () => `/api/instances/${props.inst.id}/domains`,
    (d) => (d?.domains.some((x) => x.status === 'provisioning' || x.status === 'deleting') ? 3000 : false),
  );

  const [domain, setDomain] = createSignal('');
  const [port, setPort] = createSignal('80');
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal('');
  const [removing, setRemoving] = createSignal<Domain | null>(null);

  async function add(e: Event) {
    e.preventDefault();
    setBusy(true);
    setError('');
    try {
      await post(`/api/instances/${props.inst.id}/domains`, { domain: domain().trim(), targetPort: Number(port()) });
      setDomain('');
      await reload();
    } catch (failure) {
      setError(messageOf(failure));
    }
    setBusy(false);
  }

  return (
    <>
      <Show when={data()} fallback={<Skeleton class="h-56 rounded-xl" />}>
        {(d) => (
          <>
            <Card>
              <CardHeader>
                <CardTitle class="flex items-center gap-2">
                  <GlobeIcon class="size-4" /> {t('Add a domain')}
                </CardTitle>
                <CardDescription>{t('Serve a website from this container on your own domain, with a free HTTPS certificate.')}</CardDescription>
              </CardHeader>
              <CardContent>
                <Show
                  when={d().available}
                  fallback={
                    <Alert>
                      <AlertDescription>{d().reason}</AlertDescription>
                    </Alert>
                  }
                >
                  <form class="flex flex-col gap-4" onSubmit={add}>
                    <ol class="text-muted-foreground list-decimal space-y-1 pl-5 text-sm">
                      <li>
                        {t('At your DNS provider, create an A record for the domain pointing to')}{' '}
                        <b class="text-foreground font-mono">{d().publicHost}</b>.
                      </li>
                      <li>{t('Make sure your app listens on the port below inside the container.')}</li>
                      <li>{t('Add the domain. The certificate is issued automatically.')}</li>
                    </ol>
                    <div class="grid items-end gap-3 sm:grid-cols-[minmax(0,1fr)_110px_auto]">
                      <Field>
                        <FieldLabel for="dom">{t('Domain')}</FieldLabel>
                        <Input id="dom" value={domain()} onValue={setDomain} class="font-mono" placeholder="app.example.com" autocomplete="off" spellcheck={false} />
                      </Field>
                      <Field>
                        <FieldLabel for="port">{t('Port')}</FieldLabel>
                        <Input
                          id="port"
                          value={port()}
                          class="font-mono"
                          inputmode="numeric"
                          onValue={(v) => {
                            const digits = v.replace(/\D/g, '');
                            setPort(digits);
                            return digits;
                          }}
                        />
                      </Field>
                      <Button type="submit" disabled={busy() || !domain() || !port()}>
                        <Show when={busy()} fallback={<PlusIcon data-icon="inline-start" />}>
                          <Spinner data-icon="inline-start" />
                        </Show>{' '}
                        {t('Add domain')}
                      </Button>
                    </div>
                    <Show when={error()}>
                      <FieldError>{error()}</FieldError>
                    </Show>
                  </form>
                </Show>
              </CardContent>
            </Card>

            <Card class="py-0">
              <CardContent class="px-0">
                <Show when={d().domains.length} fallback={<p class="text-muted-foreground p-6 text-sm">{t('No domains yet.')}</p>}>
                  <ul class="divide-y">
                    <For each={d().domains}>
                      {(x) => (
                        <li class="flex flex-wrap items-center gap-3 px-4 py-3">
                          <div class="min-w-0 flex-1 font-mono text-sm">
                            <Show when={x.status === 'active'} fallback={<span>{x.domain}</span>}>
                              <a href={`https://${x.domain}`} target="_blank" rel="noreferrer" class="inline-flex items-center gap-1 hover:underline">
                                {x.domain} <ExternalLinkIcon class="size-3.5" />
                              </a>
                            </Show>
                            <span class="text-muted-foreground"> → :{x.targetPort}</span>
                            <Show when={x.error}>
                              <div class="text-destructive font-sans text-xs">{x.error}</div>
                            </Show>
                          </div>
                          <Badge variant={x.status === 'failed' ? 'destructive' : x.status === 'active' ? 'secondary' : 'outline'}>{statusLabel(x.status)}</Badge>
                          <Show when={x.status !== 'deleting' && x.status !== 'provisioning'}>
                            <Button size="sm" variant="outline" class="text-destructive" onClick={() => setRemoving(x)}>
                              <Trash2Icon data-icon="inline-start" /> {t('Remove')}
                            </Button>
                          </Show>
                        </li>
                      )}
                    </For>
                  </ul>
                </Show>
              </CardContent>
            </Card>
          </>
        )}
      </Show>

      <ConfirmDialog
        open={!!removing()}
        onOpenChange={(v) => !v && setRemoving(null)}
        title={t('Remove {d}?', { d: removing()?.domain ?? '' })}
        description={t('The domain stops pointing to this container and its certificate is deleted.')}
        action={t('Remove domain')}
        destructive
        confirm={async () => {
          await del(`/api/instances/${props.inst.id}/domains/${removing()!.id}`);
          toast.success(t('Domain removed'));
          await reload();
        }}
      />
    </>
  );
}
