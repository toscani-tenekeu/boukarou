import { useNavigate, useSearchParams } from '@solidjs/router';
import { createSignal, Show } from 'solid-js';
import { AuthCard } from '@/components/AuthCard';
import { Button } from '@/components/ui/button';
import { Field, FieldError, FieldGroup, FieldLabel } from '@/components/ui/field';
import { Input } from '@/components/ui/input';
import { Spinner } from '@/components/ui/misc';
import { messageOf, post } from '@/lib/api';
import { t } from '@/lib/i18n';
import { refreshSession } from '@/lib/session';

export default function Login() {
  const [params] = useSearchParams();
  const navigate = useNavigate();
  const [username, setUsername] = createSignal('');
  const [password, setPassword] = createSignal('');
  const [code, setCode] = createSignal('');
  const [ticket, setTicket] = createSignal<string | null>(null);
  const [error, setError] = createSignal('');
  const [busy, setBusy] = createSignal(false);

  async function done() {
    await refreshSession();
    const next = typeof params.next === 'string' && params.next.startsWith('/') ? params.next : '/';
    navigate(next, { replace: true });
  }

  async function signIn(e: Event) {
    e.preventDefault();
    setBusy(true);
    setError('');
    try {
      const r = await post<{ twoFactor?: boolean; ticket?: string }>('/api/auth/login', { username: username(), password: password() });
      if (r.twoFactor) {
        setTicket(r.ticket!);
        setTimeout(() => document.getElementById('code')?.focus(), 50);
      } else await done();
    } catch (failure) {
      setError(messageOf(failure));
    }
    setBusy(false);
  }

  async function verify(e: Event) {
    e.preventDefault();
    setBusy(true);
    setError('');
    try {
      await post('/api/auth/2fa', { ticket: ticket(), code: code() });
      await done();
    } catch (failure) {
      setError(messageOf(failure));
      if (/expired|expiré/i.test(error())) setTicket(null);
    }
    setBusy(false);
  }

  return (
    <Show
      when={ticket()}
      fallback={
        <AuthCard title={t('Sign in')} description={t('Use the username and password your administrator gave you.')}>
          <form onSubmit={signIn}>
            <FieldGroup>
              <Field>
                <FieldLabel for="username">{t('Username')}</FieldLabel>
                <Input
                  id="username"
                  value={username()}
                  onValue={setUsername}
                  autocomplete="username"
                  autocapitalize="none"
                  spellcheck={false}
                  autofocus
                  required
                />
              </Field>
              <Field data-invalid={!!error() || undefined}>
                <FieldLabel for="password">{t('Password')}</FieldLabel>
                <Input id="password" value={password()} onValue={setPassword} type="password" autocomplete="current-password" required />
                <Show when={error()}>
                  <FieldError>{error()}</FieldError>
                </Show>
              </Field>
              <Button type="submit" disabled={busy() || !username() || !password()}>
                <Show when={busy()}>
                  <Spinner data-icon="inline-start" />
                </Show>
                {t('Sign in')}
              </Button>
            </FieldGroup>
          </form>
        </AuthCard>
      }
    >
      <AuthCard title={t('Two-factor sign-in')} description={t('Enter the 6-digit code from your authenticator app.')}>
        <form onSubmit={verify}>
          <FieldGroup>
            <Field data-invalid={!!error() || undefined}>
              <FieldLabel for="code">{t('Code')}</FieldLabel>
              <Input
                id="code"
                value={code()}
                onValue={setCode}
                class="text-center font-mono text-lg tracking-[0.3em]"
                inputmode="numeric"
                autocomplete="one-time-code"
                maxlength={7}
                required
              />
              <Show when={error()}>
                <FieldError>{error()}</FieldError>
              </Show>
            </Field>
            <Button type="submit" disabled={busy() || code().replace(/\s/g, '').length < 6}>
              <Show when={busy()}>
                <Spinner data-icon="inline-start" />
              </Show>
              {t('Verify')}
            </Button>
            <Button
              type="button"
              variant="ghost"
              onClick={() => {
                setTicket(null);
                setCode('');
                setError('');
              }}
            >
              {t('Back')}
            </Button>
          </FieldGroup>
        </form>
      </AuthCard>
    </Show>
  );
}
