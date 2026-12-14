import { ArrowDownIcon, ArrowUpIcon } from 'lucide-solid';
import { Show } from 'solid-js';
import { cn } from '@/lib/utils';

/** Received and sent amounts, each after an arrow. */
export function InOut(props: { down: string; up: string; downLabel?: string; upLabel?: string; class?: string }) {
  return (
    <span class={cn('inline-flex flex-wrap items-center gap-x-3 gap-y-1', props.class)}>
      <span class="inline-flex items-center gap-1">
        <ArrowDownIcon class="size-3.5 opacity-60" />
        <span class="font-mono">{props.down}</span>
        <Show when={props.downLabel}>
          <span>{props.downLabel}</span>
        </Show>
      </span>
      <span class="inline-flex items-center gap-1">
        <ArrowUpIcon class="size-3.5 opacity-60" />
        <span class="font-mono">{props.up}</span>
        <Show when={props.upLabel}>
          <span>{props.upLabel}</span>
        </Show>
      </span>
    </span>
  );
}
