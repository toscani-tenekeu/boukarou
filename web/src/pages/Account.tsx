import { CalendarIcon, KeyRoundIcon, LanguagesIcon, LogOutIcon, ShieldCheckIcon, ShieldIcon, ShieldOffIcon, UserIcon } from 'lucide-solid';
import QRCode from 'qrcode';
import { createSignal, Show } from 'solid-js';
import { CopyLine } from '@/components/app/CopyLine';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Card, CardAction, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Field, FieldDescription, FieldError, FieldLabel } from '@/components/ui/field';
import { Input } from '@/components/ui/input';
import { Spinner } from '@/components/ui/misc';
import { Select } from '@/components/ui/select';
import { toast } from '@/components/ui/sonner';
import { messageOf, post } from '@/lib/api';
import { date } from '@/lib/format';
import { lang, setLang, t, type Lang } from '@/lib/i18n';
import { refreshSession, user } from '@/lib/session';
import { setTheme, themeChoice, type ThemeChoice } from '@/lib/theme';

/** Each language in its own name, so it is never translated. */
const LANGUAGE_NAMES: Record<Lang, string> = { en: 'English', fr: 'Français' };

export default function Account() {
  const isAdmin = () => user()?.role === 'admin';

  // Password
  const [current, setCurrent] = createSignal('');
  const [password, setPassword] = createSignal('');
  const [repeat, setRepeat] = createSignal('');
  const [pwBusy, setPwBusy] = createSignal(false);
  const [pwError, setPwError] = createSignal('');
  async function changePassword(e: Event) {
    e.preventDefault();
    if (password() !== repeat()) {
      setPwError(t('The two passwords do not match.'));
      return;
    }
    setPwBusy(true);
    setPwError('');
    try {
      await post('/api/account/password', { current: current(), password: password() });
      setCurrent('');
      setPassword('');
      setRepeat('');
      toast.success(t('Password changed. Other sessions were signed out.'));
    } catch (failure) {
      setPwError(messageOf(failure));
    }
    setPwBusy(false);
  }

  // Two-factor
  const [setup, setSetup] = createSignal<{ secret: string; qr: string } | null>(null);
  const [disabling, setDisabling] = createSignal(false);
  const [code, setCode] = createSignal('');
  const [confirmPw, setConfirmPw] = createSignal('');
  const [tfBusy, setTfBusy] = createSignal(false);
  const [tfError, setTfError] = createSignal('');

  async function startSetup() {
    setTfBusy(true);
    try {
      const r = await post<{ secret: string; uri: string }>('/api/account/2fa/setup');
      setSetup({ secret: r.secret, qr: await QRCode.toDataURL(r.uri, { margin: 1, width: 200 }) });
      setCode('');
      setTfError('');
    } catch (failure) {
      toast.error(messageOf(failure));
    }
    setTfBusy(false);
  }

  async function enable(e: Event) {
    e.preventDefault();
    setTfBusy(true);
    setTfError('');
    try {
      await post('/api/account/2fa/enable', { code: code() });
      setSetup(null);
      await refreshSession();
      toast.success(t('Two-factor sign-in is on'));
    } catch (failure) {
      setTfError(messageOf(failure));
    }
    setTfBusy(false);
  }

  async function disable(e: Event) {
    e.preventDefault();
    setTfBusy(true);
    setTfError('');
    try {
      await post('/api/account/2fa/disable', { password: confirmPw(), code: code() });
      setDisabling(false);
      await refreshSession();
      toast.success(t('Two-factor sign-in is off'));
    } catch (failure) {
      setTfError(messageOf(failure));
    }
    setTfBusy(false);
  }

  function openDisable() {
    setDisabling(true);
    setCode('');
    setConfirmPw('');
    setTfError('');
  }

  async function revoke() {
    try {
      await post('/api/account/sessions/revoke');
      toast.success(t('Other sessions signed out'));
    } catch (failure) {
      toast.error(messageOf(failure));
    }
  }

  return (
    <>
      <Show when={user()}>
        {(u) => (
          <>
            <div>
              <h2 class="text-2xl font-semibold tracking-tight">{t('Account & security')}</h2>
              <p class="text-muted-foreground mt-1 flex flex-wrap items-center gap-x-4 gap-y-1 text-sm">
                <span class="inline-flex items-center gap-1.5">
                  <UserIcon class="size-3.5 opacity-60" />
                  <span class="font-mono">{u().username}</span>
                </span>
                <span class="inline-flex items-center gap-1.5">
                  <ShieldIcon class="size-3.5 opacity-60" />
                  {isAdmin() ? t('Administrator') : t('User')}
                </span>
                <span class="inline-flex items-center gap-1.5">
                  <CalendarIcon class="size-3.5 opacity-60" />
                  {t('Member since {d}', { d: date(u().createdAt) })}
                </span>
              </p>
            </div>

            <div class="flex max-w-3xl flex-col gap-5">
              <Show
                when={!isAdmin()}
                fallback={
                  <Card>
                    <CardHeader>
                      <CardTitle class="flex items-center gap-2">
                        <KeyRoundIcon class="size-4" /> {t('Password')}
                      </CardTitle>
                      <CardDescription>{t('For safety, the administrator password can only be changed on the server.')}</CardDescription>
                    </CardHeader>
                    <CardContent class="flex flex-col gap-2">
                      <CopyLine text="sudo boukarou reset-admin-password" />
                      <p class="text-muted-foreground text-xs">{t('Add --prompt to type your own password instead of getting a random one.')}</p>
                    </CardContent>
                  </Card>
                }
              >
                <Card>
                  <CardHeader>
                    <CardTitle class="flex items-center gap-2">
                      <KeyRoundIcon class="size-4" /> {t('Password')}
                    </CardTitle>
                  </CardHeader>
                  <CardContent>
                    <form class="flex flex-col gap-4" onSubmit={changePassword}>
                      <div class="grid gap-4 sm:grid-cols-3">
                        <Field>
                          <FieldLabel for="pw-cur">{t('Current password')}</FieldLabel>
                          <Input id="pw-cur" value={current()} onValue={setCurrent} type="password" autocomplete="current-password" />
                        </Field>
                        <Field>
                          <FieldLabel for="pw-new">{t('New password')}</FieldLabel>
                          <Input id="pw-new" value={password()} onValue={setPassword} type="password" autocomplete="new-password" />
                        </Field>
                        <Field>
                          <FieldLabel for="pw-rep">{t('Repeat new password')}</FieldLabel>
                          <Input id="pw-rep" value={repeat()} onValue={setRepeat} type="password" autocomplete="new-password" />
                        </Field>
                      </div>
                      <FieldDescription>{t('At least 10 characters.')}</FieldDescription>
                      <Show when={pwError()}>
                        <FieldError>{pwError()}</FieldError>
                      </Show>
                      <div>
                        <Button type="submit" disabled={pwBusy() || !current() || password().length < 10}>
                          <Show when={pwBusy()}>
                            <Spinner data-icon="inline-start" />
                          </Show>{' '}
                          {t('Change password')}
                        </Button>
                      </div>
                    </form>
                  </CardContent>
                </Card>
              </Show>

              <Card>
                <CardHeader>
                  <CardTitle class="flex items-center gap-2">
                    <ShieldCheckIcon class="size-4" /> {t('Two-factor sign-in')}
                    <Badge variant={u().totpEnabled ? 'secondary' : 'outline'}>{u().totpEnabled ? t('On') : t('Off')}</Badge>
                  </CardTitle>
                  <CardDescription>{t('Ask for a code from an authenticator app (Aegis, Google Authenticator, 1Password…) after your password.')}</CardDescription>
                  <CardAction>
                    <Show
                      when={u().totpEnabled}
                      fallback={
                        <Button variant="outline" disabled={tfBusy()} onClick={startSetup}>
                          <Show when={tfBusy()} fallback={<ShieldCheckIcon data-icon="inline-start" />}>
                            <Spinner data-icon="inline-start" />
                          </Show>{' '}
                          {t('Turn on')}
                        </Button>
                      }
                    >
                      <Button variant="outline" class="text-destructive" onClick={openDisable}>
                        <ShieldOffIcon data-icon="inline-start" /> {t('Turn off')}
                      </Button>
                    </Show>
                  </CardAction>
                </CardHeader>
              </Card>

              <Card>
                <CardHeader>
                  <CardTitle class="flex items-center gap-2">
                    <LogOutIcon class="size-4" /> {t('Sessions')}
                  </CardTitle>
                  <CardDescription>{t('Sign out every other browser where your account is signed in.')}</CardDescription>
                  <CardAction>
                    <Button variant="outline" onClick={revoke}>
                      <LogOutIcon data-icon="inline-start" /> {t('Sign out others')}
                    </Button>
                  </CardAction>
                </CardHeader>
              </Card>

              <Card>
                <CardHeader>
                  <CardTitle class="flex items-center gap-2">
                    <LanguagesIcon class="size-4" /> {t('Preferences')}
                  </CardTitle>
                </CardHeader>
                <CardContent class="grid gap-4 sm:grid-cols-2">
                  <Field>
                    <FieldLabel>{t('Language')}</FieldLabel>
                    <Select
                      class="w-full"
                      aria-label={t('Language')}
                      value={lang()}
                      onChange={(v) => setLang(v as Lang)}
                      options={(['en', 'fr'] as const).map((value) => ({ value, label: LANGUAGE_NAMES[value] }))}
                    />
                  </Field>
                  <Field>
                    <FieldLabel>{t('Theme')}</FieldLabel>
                    <Select
                      class="w-full"
                      aria-label={t('Theme')}
                      value={themeChoice()}
                      onChange={(v) => setTheme(v as ThemeChoice)}
                      options={[
                        { value: 'auto', label: t('System') },
                        { value: 'light', label: t('Light') },
                        { value: 'dark', label: t('Dark') },
                      ]}
                    />
                  </Field>
                </CardContent>
              </Card>
            </div>
          </>
        )}
      </Show>

      <Dialog open={!!setup()} onOpenChange={(v) => !v && setSetup(null)}>
        <Show when={setup()}>
          {(s) => (
            <DialogContent class="sm:max-w-md">
              <DialogHeader>
                <DialogTitle>{t('Set up two-factor sign-in')}</DialogTitle>
                <DialogDescription>{t('Scan the code with your authenticator app, then enter the 6-digit code it shows.')}</DialogDescription>
              </DialogHeader>
              <form id="tf-on" class="flex flex-col gap-4" onSubmit={enable}>
                <div class="flex flex-wrap items-center gap-4">
                  <img src={s().qr} alt="" width="160" height="160" class="rounded-md border bg-white" />
                  <div class="min-w-0 flex-1 text-sm">
                    <p class="text-muted-foreground">{t('Or enter this key by hand:')}</p>
                    <code class="font-mono text-xs break-all">{s().secret}</code>
                  </div>
                </div>
                <Field data-invalid={!!tfError() || undefined}>
                  <FieldLabel for="tf-code">{t('Code')}</FieldLabel>
                  <Input
                    id="tf-code"
                    value={code()}
                    onValue={setCode}
                    class="font-mono tracking-widest"
                    inputmode="numeric"
                    autocomplete="one-time-code"
                    maxlength={7}
                  />
                  <Show when={tfError()}>
                    <FieldError>{tfError()}</FieldError>
                  </Show>
                </Field>
              </form>
              <DialogFooter>
                <Button variant="outline" onClick={() => setSetup(null)}>
                  {t('Cancel')}
                </Button>
                <Button type="submit" form="tf-on" disabled={tfBusy() || code().trim().length < 6}>
                  <Show when={tfBusy()}>
                    <Spinner data-icon="inline-start" />
                  </Show>{' '}
                  {t('Turn on')}
                </Button>
              </DialogFooter>
            </DialogContent>
          )}
        </Show>
      </Dialog>

      <Dialog open={disabling()} onOpenChange={setDisabling}>
        <DialogContent class="sm:max-w-md">
          <DialogHeader>
            <DialogTitle>{t('Turn off two-factor sign-in')}</DialogTitle>
            <DialogDescription>{t('Confirm with your password and a current code.')}</DialogDescription>
          </DialogHeader>
          <form id="tf-off" class="flex flex-col gap-4" onSubmit={disable}>
            <Field>
              <FieldLabel for="tf-pw">{t('Password')}</FieldLabel>
              <Input id="tf-pw" value={confirmPw()} onValue={setConfirmPw} type="password" autocomplete="current-password" />
            </Field>
            <Field data-invalid={!!tfError() || undefined}>
              <FieldLabel for="tf-code2">{t('Code')}</FieldLabel>
              <Input id="tf-code2" value={code()} onValue={setCode} class="font-mono tracking-widest" inputmode="numeric" maxlength={7} />
              <Show when={tfError()}>
                <FieldError>{tfError()}</FieldError>
              </Show>
            </Field>
          </form>
          <DialogFooter>
            <Button variant="outline" onClick={() => setDisabling(false)}>
              {t('Cancel')}
            </Button>
            <Button type="submit" form="tf-off" variant="destructive" disabled={tfBusy() || !confirmPw() || code().trim().length < 6}>
              <Show when={tfBusy()}>
                <Spinner data-icon="inline-start" />
              </Show>{' '}
              {t('Turn off')}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  );
}
