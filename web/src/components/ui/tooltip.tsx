import { Tooltip as KTooltip } from '@kobalte/core/tooltip';
import type { JSX } from 'solid-js';
import { cn } from '@/lib/utils';

export const TooltipRoot = KTooltip;
export const TooltipTrigger = KTooltip.Trigger;

export function TooltipContent(props: { class?: string; children: JSX.Element }) {
  return (
    <KTooltip.Portal>
      <KTooltip.Content
        data-slot="tooltip-content"
        class={cn(
          'data-open:animate-in data-open:fade-in-0 data-open:zoom-in-95 data-closed:animate-out data-closed:fade-out-0 data-closed:zoom-out-95 inline-flex items-center gap-1.5 rounded-md px-3 py-1.5 text-xs bg-foreground text-background z-50 w-fit max-w-xs origin-(--kb-tooltip-content-transform-origin)',
          props.class,
        )}
      >
        {props.children}
        <KTooltip.Arrow size={10} class="text-foreground" />
      </KTooltip.Content>
    </KTooltip.Portal>
  );
}
