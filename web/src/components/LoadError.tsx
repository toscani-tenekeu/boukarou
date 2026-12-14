import { TriangleAlertIcon } from 'lucide-solid';
import { Show } from 'solid-js';
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert';
import { t } from '@/lib/i18n';

export function LoadError(props: { message: string }) {
  return (
    <Show when={props.message}>
      <Alert variant="destructive">
        <TriangleAlertIcon />
        <AlertTitle>{t('This could not be loaded')}</AlertTitle>
        <AlertDescription>{props.message}</AlertDescription>
      </Alert>
    </Show>
  );
}
