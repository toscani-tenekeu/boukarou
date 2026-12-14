import { CheckIcon, CopyIcon } from 'lucide-solid';
import { createSignal, Show } from 'solid-js';
import { Button } from '@/components/ui/button';
import { t } from '@/lib/i18n';

export function CopyLine(props: { text: string }) {
  const [copied, setCopied] = createSignal(false);

  async function copy() {
    try {
      await navigator.clipboard.writeText(props.text);
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch {
      // The browser refused; the text stays selectable.
    }
  }

  return (
    <div class="bg-muted/60 flex items-center gap-2 rounded-md border py-1 pr-1 pl-3">
      <code class="min-w-0 flex-1 truncate font-mono text-sm select-all">{props.text}</code>
      <Button variant="ghost" size="icon-sm" aria-label={copied() ? t('Copied') : t('Copy')} onClick={copy}>
        <Show when={copied()} fallback={<CopyIcon />}>
          <CheckIcon />
        </Show>
      </Button>
    </div>
  );
}
