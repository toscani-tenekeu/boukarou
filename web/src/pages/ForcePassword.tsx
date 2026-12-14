import { useNavigate } from '@solidjs/router';
import { createSignal, Show } from 'solid-js';
import { AuthCard } from '@/components/AuthCard';
import { Button } from '@/components/ui/button';
import { Field, FieldDescription, FieldError, FieldGroup, FieldLabel } from '@/components/ui/field';
import { Input } from '@/components/ui/input';
import { Spinner } from '@/components/ui/misc';
import { messageOf, post } from '@/lib/api';
import { t } from '@/lib/i18n';
import { refreshSession, setUser } from '@/lib/session';

export default function ForcePassword() {
  const navigate = useNavigate();
  const [current, setCurrent] = createSignal('');
  const [password, setPassword] = createSignal('');
  const [repeat, setRepeat] = createSignal('');
  const [error, setError] = createSignal('');
  const [busy, setBusy] = createSignal(false);

  async function save(e: Event) {
    e.preventDefault();
    if (password() !== repeat()) {
      setError(t('The two passwords do not match.'));
      return;
    }
    setBusy(true);
    setError('');
    try {
      await post('/api/account/password', { current: current(), password: password() });
      await refreshSession();
      navigate('/', { replace: true });
    } catch (failure) {
      setError(messageOf(failure));
    }
    setBusy(false);
  }

  async function signOut() {
    await post('/api/auth/logout').catch(() => null);
    setUser(null);
    navigate('/login');
  }

  return (
    <AuthCard
      title={t('Choose your password')}
      description={t('Your administrator gave you a temporary password. Choose your own before you continue.')}
    >
      <form onSubmit={save}>
        <FieldGroup>
          <Field>
            <FieldLabel for="current">{t('Temporary password')}</FieldLabel>
            <Input id="current" value={current()} onValue={setCurrent} type="password" autocomplete="current-password" required />
          </Field>
          <Field>
            <FieldLabel for="new">{t('New password')}</FieldLabel>
            <Input id="new" value={password()} onValue={setPassword} type="password" autocomplete="new-password" minlength={10} required />
            <FieldDescription>{t('At least 10 characters.')}</FieldDescription>
          </Field>
          <Field data-invalid={!!error() || undefined}>
            <FieldLabel for="repeat">{t('Repeat new password')}</FieldLabel>
            <Input id="repeat" value={repeat()} onValue={setRepeat} type="password" autocomplete="new-password" required />
            <Show when={error()}>
              <FieldError>{error()}</FieldError>
            </Show>
          </Field>
          <Button type="submit" disabled={busy() || password().length < 10 || !current()}>
            <Show when={busy()}>
              <Spinner data-icon="inline-start" />
            </Show>
            {t('Save and continue')}
          </Button>
          <Button type="button" variant="ghost" onClick={signOut}>
            {t('Sign out')}
          </Button>
        </FieldGroup>
      </form>
    </AuthCard>
  );
}
