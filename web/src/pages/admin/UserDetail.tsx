import { A, useNavigate, useParams } from '@solidjs/router';
import { BanIcon, CalendarIcon, CheckIcon, ChevronRightIcon, CpuIcon, KeyRoundIcon, LogInIcon, ShieldOffIcon, Trash2Icon, UserIcon } from 'lucide-solid';
import { createEffect, createSignal, on, Show } from 'solid-js';
import { ConfirmDialog } from '@/components/app/ConfirmDialog';
import { InstanceTable } from '@/components/app/InstanceTable';
import { LimitsEditor } from '@/components/app/LimitsEditor';
import { SecretDialog } from '@/components/app/SecretDialog';
import { LoadError } from '@/components/LoadError';
import { Alert, AlertDescription } from '@/components/ui/alert';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Card, CardAction, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card';
import { Field, FieldLabel } from '@/components/ui/field';
import { Input } from '@/components/ui/input';
import { Skeleton, Spinner } from '@/components/ui/misc';
import { toast } from '@/components/ui/sonner';
import { del, messageOf, patch, post } from '@/lib/api';
import { ago, date } from '@/lib/format';
import { t } from '@/lib/i18n';
import { fromDraft, toDraft, type LimitDraft } from '@/lib/limits';
import { createApiResource } from '@/lib/resource';
import type { AdminUser, Instance } from '@/lib/types';

export default function UserDetail() {
  const params = useParams();
  const navigate = useNavigate();
  const uid = () => String(params.uid);
  const { data, error, reload } = createApiResource<{ user: AdminUser; instances: Instance[] }>(() => `/api/admin/users/${uid()}`);
  const u = () => data()?.user;
  const isAdmin = () => u()?.role === 'admin';

  const [limits, setLimits] = createSignal<LimitDraft | null>(null);
  const [note, setNote] = createSignal('');
  const [saving, setSaving] = createSignal(false);
  const [password, setPassword] = createSignal<string | null>(null);
  const [confirmDelete, setConfirmDelete] = createSignal(false);

  // Fill the form when another user is loaded, not on every refresh.
  createEffect(
    on(
      () => u()?.id,
      () => {
        const user = u();
        if (user) {
          setLimits(toDraft(user.limits));
          setNote(user.note);
        }
      },
    ),
  );

  async function act(fn: () => Promise<unknown>, ok: string) {
    try {
      await fn();
      toast.success(ok);
      await reload();
    } catch (failure) {
      toast.error(messageOf(failure));
    }
  }

  async function save() {
    setSaving(true);
    await act(() => patch(`/api/admin/users/${uid()}`, { limits: fromDraft(limits()!), note: note() }), t('Saved'));
    setSaving(false);
  }

  return (
    <>
      <LoadError message={data() ? '' : error()} />
      <Show
        when={u() && data() ? data() : null}
        fallback={
          <Show when={!error()}>
            <Skeleton class="h-80 rounded-xl" />
          </Show>
        }
      >
        {(d) => {
          const user = () => d().user;
          return (
            <>
              <nav class="text-muted-foreground flex items-center gap-1 text-sm">
                <A href="/admin/users" class="hover:text-foreground">
                  {t('Users')}
                </A>
                <ChevronRightIcon class="size-3.5" />
                <span class="text-foreground font-mono">{user().username}</span>
              </nav>
              <div class="flex flex-wrap items-end justify-between gap-3">
                <div>
                  <h2 class="font-mono text-2xl font-semibold tracking-tight">{user().username}</h2>
                  <p class="text-muted-foreground mt-1 flex flex-wrap items-center gap-x-4 gap-y-1 text-sm">
                    <span class="inline-flex items-center gap-1.5">
                      <UserIcon class="size-3.5 opacity-60" />
                      {isAdmin() ? t('Administrator') : t('User')}
                    </span>
                    <span class="inline-flex items-center gap-1.5">
                      <CalendarIcon class="size-3.5 opacity-60" />
                      {t('created {d}', { d: date(user().createdAt) })}
                    </span>
                    <span class="inline-flex items-center gap-1.5">
                      <LogInIcon class="size-3.5 opacity-60" />
                      {t('last sign-in {d}', { d: ago(user().lastLoginAt) })}
                    </span>
                    <Show when={user().disabled}>
                      <Badge variant="destructive">{t('Disabled')}</Badge>
                    </Show>
                  </p>
                </div>
                <Show when={!isAdmin()}>
                  <div class="flex flex-wrap gap-2">
                    <Button
                      variant="outline"
                      onClick={() =>
                        act(
                          async () => setPassword((await post<{ password: string }>(`/api/admin/users/${user().id}/reset-password`)).password),
                          t('Password reset'),
                        )
                      }
                    >
                      <KeyRoundIcon data-icon="inline-start" /> {t('Reset password')}
                    </Button>
                    <Show when={user().totpEnabled}>
                      <Button variant="outline" onClick={() => act(() => post(`/api/admin/users/${user().id}/reset-2fa`), t('Two-factor sign-in removed'))}>
                        <ShieldOffIcon data-icon="inline-start" /> {t('Reset 2FA')}
                      </Button>
                    </Show>
                    <Button
                      variant="outline"
                      onClick={() =>
                        act(
                          () => patch(`/api/admin/users/${user().id}`, { disabled: !user().disabled }),
                          user().disabled ? t('Account enabled') : t('Account disabled'),
                        )
                      }
                    >
                      <Show when={user().disabled} fallback={<BanIcon data-icon="inline-start" />}>
                        <CheckIcon data-icon="inline-start" />
                      </Show>{' '}
                      {user().disabled ? t('Enable') : t('Disable')}
                    </Button>
                  </div>
                </Show>
              </div>

              <Show
                when={!isAdmin()}
                fallback={
                  <Alert>
                    <AlertDescription>
                      {t('The administrator has no limits. Its password is reset on the server with: sudo boukarou reset-admin-password')}
                    </AlertDescription>
                  </Alert>
                }
              >
                <Card>
                  <CardHeader>
                    <CardTitle class="flex items-center gap-2">
                      <CpuIcon class="size-4" /> {t('Limits')}
                    </CardTitle>
                    <CardDescription>{t('Lowering a limit never touches existing containers; it only blocks new ones and growth.')}</CardDescription>
                  </CardHeader>
                  <CardContent class="flex flex-col gap-5">
                    <Show when={limits()}>{(l) => <LimitsEditor value={l()} onChange={setLimits} />}</Show>
                    <Field>
                      <FieldLabel for="u-note">{t('Note (only you see it)')}</FieldLabel>
                      <Input id="u-note" value={note()} onValue={setNote} maxlength={300} />
                    </Field>
                    <div>
                      <Button disabled={saving()} onClick={save}>
                        <Show when={saving()}>
                          <Spinner data-icon="inline-start" />
                        </Show>{' '}
                        {t('Save changes')}
                      </Button>
                    </div>
                  </CardContent>
                </Card>
              </Show>

              <h3 class="text-lg font-semibold">
                {t('Containers')} <span class="text-muted-foreground font-normal">| {d().instances.length}</span>
              </h3>
              <Show
                when={d().instances.length}
                fallback={<p class="text-muted-foreground rounded-xl border border-dashed p-6 text-sm">{t('No containers.')}</p>}
              >
                <InstanceTable items={d().instances} />
              </Show>

              <Show when={!isAdmin()}>
                <Card class="border-destructive/30">
                  <CardHeader>
                    <CardTitle class="flex items-center gap-2">
                      <Trash2Icon class="size-4" /> {t('Delete user')}
                    </CardTitle>
                    <CardDescription>{t('Deletes the account and all of its containers, snapshots and domains.')}</CardDescription>
                    <CardAction>
                      <Button variant="destructive" onClick={() => setConfirmDelete(true)}>
                        <Trash2Icon data-icon="inline-start" /> {t('Delete…')}
                      </Button>
                    </CardAction>
                  </CardHeader>
                </Card>
              </Show>

              <SecretDialog
                title={t('New temporary password')}
                description={t('Give it to {u}. They will choose their own at next sign-in. All their sessions were signed out.', { u: user().username })}
                secret={password()}
                onClose={() => setPassword(null)}
              />
              <ConfirmDialog
                open={confirmDelete()}
                onOpenChange={setConfirmDelete}
                title={t('Delete {u}?', { u: user().username })}
                description={
                  d().instances.length
                    ? t('This also deletes {n} container(s) for good.', { n: d().instances.length })
                    : t('The account is removed for good.')
                }
                word={user().username}
                action={t('Delete user')}
                destructive
                confirm={async () => {
                  const name = user().username;
                  await del(`/api/admin/users/${user().id}`, { confirm: name });
                  toast.success(t('{u} deleted', { u: name }));
                  navigate('/admin/users');
                }}
              />
            </>
          );
        }}
      </Show>
    </>
  );
}
