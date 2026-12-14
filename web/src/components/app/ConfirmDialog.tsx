import { createEffect, createSignal, on, Show } from 'solid-js';
import {
  AlertDialog, AlertDialogCancel, AlertDialogContent, AlertDialogDescription, AlertDialogFooter, AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/dialog';
import { Button } from '@/components/ui/button';
import { Field, FieldLabel } from '@/components/ui/field';
import { Input } from '@/components/ui/input';
import { Spinner } from '@/components/ui/misc';
import { messageOf } from '@/lib/api';
import { t } from '@/lib/i18n';

export function ConfirmDialog(props: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  title: string;
  description: string;
  action: string;
  /** When set, the action only unlocks once this word is typed. */
  word?: string;
  destructive?: boolean;
  confirm: () => Promise<unknown>;
}) {
  const [typed, setTyped] = createSignal('');
  const [busy, setBusy] = createSignal(false);
  const [error, setError] = createSignal('');
  createEffect(
    on(
      () => props.open,
      (open) => {
        if (open) {
          setTyped('');
          setError('');
        }
      },
    ),
  );

  const ready = () => !props.word || typed() === props.word;

  async function run() {
    setBusy(true);
    setError('');
    try {
      await props.confirm();
      props.onOpenChange(false);
    } catch (failure) {
      setError(messageOf(failure));
    }
    setBusy(false);
  }

  return (
    <AlertDialog open={props.open} onOpenChange={props.onOpenChange}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>{props.title}</AlertDialogTitle>
          <AlertDialogDescription>{props.description}</AlertDialogDescription>
        </AlertDialogHeader>
        <Show when={props.word}>
          <form
            id="confirm-form"
            onSubmit={(e) => {
              e.preventDefault();
              if (ready()) void run();
            }}
          >
            <Field>
              <FieldLabel for="confirm-word">{t('Type {w} to confirm', { w: props.word! })}</FieldLabel>
              <Input id="confirm-word" value={typed()} onValue={setTyped} class="font-mono" autocomplete="off" spellcheck={false} />
            </Field>
          </form>
        </Show>
        <Show when={error()}>
          <p class="text-destructive text-sm">{error()}</p>
        </Show>
        <AlertDialogFooter>
          <AlertDialogCancel disabled={busy()}>{t('Cancel')}</AlertDialogCancel>
          <Button variant={props.destructive ? 'destructive' : 'default'} disabled={!ready() || busy()} onClick={run}>
            <Show when={busy()}>
              <Spinner data-icon="inline-start" />
            </Show>
            {props.action}
          </Button>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
