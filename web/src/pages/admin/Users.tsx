import { A, useNavigate, useSearchParams } from '@solidjs/router';
import { UserPlusIcon } from 'lucide-solid';
import { createEffect, createSignal, For, Show } from 'solid-js';
import { LimitsEditor } from '@/components/app/LimitsEditor';
import { SecretDialog } from '@/components/app/SecretDialog';
import { LoadError } from '@/components/LoadError';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Card, CardContent } from '@/components/ui/card';
import { Switch } from '@/components/ui/checkbox';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Field, FieldDescription, FieldError, FieldLabel } from '@/components/ui/field';
import { Input } from '@/components/ui/input';
import { Skeleton, Spinner, Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@/components/ui/misc';
import { api, messageOf, post } from '@/lib/api';
import { ago, memory } from '@/lib/format';
import { t } from '@/lib/i18n';
import { fromDraft, LIMIT_FIELDS, toDraft, type LimitDraft } from '@/lib/limits';
import { createApiResource } from '@/lib/resource';
import type { AdminUser, Limits } from '@/lib/types';

const cell = (used: number, max: number | null, fmt: (n: number) => string = String) => ({ used: fmt(used), max: max == null ? '∞' : fmt(max) });

export default function Users() {
  const [params, setParams] = useSearchParams();
  const navigate = useNavigate();
  const { data, error, reload } = createApiResource<{ users: AdminUser[] }>('/api/admin/users');

  const [creating, setCreating] = createSignal(false);
  const [created, setCreated] = createSignal<{ username: string; password: string } | null>(null);
  const [username, setUsername] = createSignal('');
  const [password, setPassword] = createSignal('');
  const [note, setNote] = createSignal('');
  const [mustChange, setMustChange] = createSignal(true);
  const [limits, setLimits] = createSignal<LimitDraft | null>(null);
  const [busy, setBusy] = createSignal(false);
  const [formError, setFormError] = createSignal('');

  async function openCreate() {
    setUsername('');
    setPassword('');
    setNote('');
    setFormError('');
    setMustChange(true);
    setLimits(null);
    setCreating(true);
    try {
      const { settings: s } = await api<{ settings: Record<string, string> }>('/api/admin/settings');
      setLimits(
        toDraft(
          Object.fromEntries(
            LIMIT_FIELDS.map((f) => [f.key, s[`default_${f.key}`] === '' ? null : Number(s[`default_${f.key}`])]),
          ) as Partial<Limits>,
        ),
      );
    } catch (failure) {
      setFormError(messageOf(failure));
    }
  }

  // /admin/users?new=1 (the Overview's "New user" button) opens the form straight away.
  createEffect(() => {
    if (params.new) {
      void openCreate();
      setParams({ new: undefined }, { replace: true });
    }
  });

  async function create(e: Event) {
    e.preventDefault();
    setBusy(true);
    setFormError('');
    try {
      const r = await post<{ user: AdminUser; password: string }>('/api/admin/users', {
        username: username(),
        password: password() || undefined,
        note: note(),
        mustChange: mustChange(),
        limits: fromDraft(limits()!),
      });
      setCreating(false);
      setCreated({ username: r.user.username, password: r.password });
      await reload();
    } catch (failure) {
      setFormError(messageOf(failure));
    }
    setBusy(false);
  }

  return (
    <>
      <div class="flex flex-wrap items-end justify-between gap-3">
        <div>
          <h2 class="text-2xl font-semibold tracking-tight">{t('Users')}</h2>
          <p class="text-muted-foreground text-sm">
            {t('Everyone who can sign in, and the limits you give them. Everything is free; limits only protect your server.')}
          </p>
        </div>
        <Button onClick={openCreate}>
          <UserPlusIcon data-icon="inline-start" /> {t('New user')}
        </Button>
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
        {(d) => (
          <Card class="py-0">
            <CardContent class="px-0">
              <Table>
                <TableHeader>
                  <TableRow>
                    <TableHead class="pl-4">{t('Username')}</TableHead>
                    <TableHead>{t('Containers')}</TableHead>
                    <TableHead class="hidden md:table-cell">{t('vCPU')}</TableHead>
                    <TableHead class="hidden md:table-cell">{t('Memory')}</TableHead>
                    <TableHead class="hidden md:table-cell">{t('Disk')}</TableHead>
                    <TableHead class="hidden pr-4 lg:table-cell">{t('Last sign-in')}</TableHead>
                  </TableRow>
                </TableHeader>
                <TableBody>
                  <For each={d().users}>
                    {(u) => (
                      <TableRow class="cursor-pointer" onClick={() => navigate(`/admin/users/${u.id}`)}>
                        <TableCell class="pl-4">
                          <div class="flex flex-wrap items-center gap-1.5">
                            <A href={`/admin/users/${u.id}`} class="font-mono font-medium hover:underline" onClick={(e) => e.stopPropagation()}>
                              {u.username}
                            </A>
                            <Show when={u.role === 'admin'}>
                              <Badge>{t('Admin')}</Badge>
                            </Show>
                            <Show when={u.disabled}>
                              <Badge variant="destructive">{t('Disabled')}</Badge>
                            </Show>
                            <Show when={u.mustChangePassword}>
                              <Badge variant="outline">{t('Temporary password')}</Badge>
                            </Show>
                            <Show when={u.totpEnabled}>
                              <Badge variant="secondary">2FA</Badge>
                            </Show>
                          </div>
                        </TableCell>
                        <For
                          each={[
                            cell(u.usage.instances, u.limits.max_instances),
                            cell(u.usage.cpu, u.limits.max_cpu),
                            cell(u.usage.memoryMb, u.limits.max_memory_mb, memory),
                            cell(u.usage.diskGb, u.limits.max_disk_gb, (n) => `${n} GB`),
                          ]}
                        >
                          {(c, i) => (
                            <TableCell class="font-mono whitespace-nowrap" classList={{ 'hidden md:table-cell': i() > 0 }}>
                              {c.used} <span class="text-muted-foreground">/ {c.max}</span>
                            </TableCell>
                          )}
                        </For>
                        <TableCell class="text-muted-foreground hidden pr-4 lg:table-cell">{ago(u.lastLoginAt)}</TableCell>
                      </TableRow>
                    )}
                  </For>
                </TableBody>
              </Table>
            </CardContent>
          </Card>
        )}
      </Show>

      <Dialog open={creating()} onOpenChange={setCreating}>
        <DialogContent class="max-h-[90svh] overflow-y-auto sm:max-w-2xl">
          <DialogHeader>
            <DialogTitle>{t('New user')}</DialogTitle>
            <DialogDescription>{t('Limits start from the defaults in Settings. Leave a field on Unlimited to allow any amount.')}</DialogDescription>
          </DialogHeader>
          <form id="new-user" class="flex flex-col gap-4" onSubmit={create}>
            <div class="grid gap-4 sm:grid-cols-2">
              <Field>
                <FieldLabel for="nu-name">{t('Username')}</FieldLabel>
                <Input
                  id="nu-name"
                  class="font-mono"
                  autocomplete="off"
                  spellcheck={false}
                  value={username()}
                  onValue={(v) => setUsername(v.toLowerCase())}
                />
                <FieldDescription>{t('Lowercase, 3–32 characters.')}</FieldDescription>
              </Field>
              <Field>
                <FieldLabel for="nu-pw">{t('Temporary password')}</FieldLabel>
                <Input id="nu-pw" value={password()} onValue={setPassword} class="font-mono" autocomplete="new-password" />
                <FieldDescription>{t('Leave empty to generate one.')}</FieldDescription>
              </Field>
            </div>
            <Field>
              <FieldLabel for="nu-note">{t('Note (only you see it)')}</FieldLabel>
              <Input id="nu-note" value={note()} onValue={setNote} maxlength={300} />
            </Field>
            <label class="flex items-center gap-2 text-sm">
              <Switch checked={mustChange()} onChange={setMustChange} /> {t('Ask them to choose a new password at first sign-in')}
            </label>
            <h3 class="text-sm font-medium">{t('Limits')}</h3>
            <Show
              when={limits()}
              fallback={
                <div class="grid gap-3 sm:grid-cols-2">
                  <For each={[1, 2, 3, 4]}>{() => <Skeleton class="h-16" />}</For>
                </div>
              }
            >
              {(l) => <LimitsEditor value={l()} onChange={setLimits} />}
            </Show>
            <Show when={formError()}>
              <FieldError>{formError()}</FieldError>
            </Show>
          </form>
          <DialogFooter>
            <Button variant="outline" onClick={() => setCreating(false)}>
              {t('Cancel')}
            </Button>
            <Button type="submit" form="new-user" disabled={busy() || !username() || !limits()}>
              <Show when={busy()} fallback={<UserPlusIcon data-icon="inline-start" />}>
                <Spinner data-icon="inline-start" />
              </Show>{' '}
              {t('Create user')}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <SecretDialog
        title={t('{u} can sign in', { u: created()?.username ?? '' })}
        description={t('Give them this password. It is not shown again.')}
        secret={created()?.password ?? null}
        onClose={() => setCreated(null)}
      />
    </>
  );
}
