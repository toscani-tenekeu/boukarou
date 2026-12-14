import { Show } from 'solid-js';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { t } from '@/lib/i18n';
import { CopyLine } from './CopyLine';

/** Shows a generated password once; it only closes with the button, the X or Escape. */
export function SecretDialog(props: { title: string; description: string; secret: string | null; onClose: () => void }) {
  return (
    <Dialog open={!!props.secret} onOpenChange={(open) => !open && props.onClose()}>
      <Show when={props.secret}>
        {(secret) => (
          <DialogContent class="sm:max-w-md" onInteractOutside={(e) => e.preventDefault()}>
            <DialogHeader>
              <DialogTitle>{props.title}</DialogTitle>
              <DialogDescription>{props.description}</DialogDescription>
            </DialogHeader>
            <CopyLine text={secret()} />
            <DialogFooter>
              <Button onClick={() => props.onClose()}>{t('I saved it')}</Button>
            </DialogFooter>
          </DialogContent>
        )}
      </Show>
    </Dialog>
  );
}
