import { ToggleGroup as KToggleGroup } from '@kobalte/core/toggle-group';
import type { JSX } from 'solid-js';
import { cn } from '@/lib/utils';

/** A row of toggles where exactly one is pressed (outline, small, joined: the look the time-range picker uses). */
export function ToggleGroup(props: { value: string; onChange: (value: string) => void; class?: string; 'aria-label'?: string; children: JSX.Element }) {
  return (
    <KToggleGroup
      data-slot="toggle-group"
      data-size="sm"
      data-spacing={0}
      data-variant="outline"
      aria-label={props['aria-label']}
      value={props.value}
      onChange={(v) => v && props.onChange(v)}
      style={{ '--gap': 0 }}
      class={cn(
        'rounded-lg data-[size=sm]:rounded-[min(var(--radius-md),10px)] group/toggle-group flex w-fit flex-row items-center gap-[--spacing(var(--gap))] data-vertical:flex-col data-vertical:items-stretch',
        props.class,
      )}
    >
      {props.children}
    </KToggleGroup>
  );
}

export function ToggleGroupItem(props: { value: string; class?: string; children: JSX.Element }) {
  return (
    <KToggleGroup.Item
      data-slot="toggle-group-item"
      data-variant="outline"
      data-size="sm"
      data-spacing={0}
      value={props.value}
      class={cn(
        'group-data-[spacing=0]/toggle-group:rounded-none group-data-[spacing=0]/toggle-group:px-2 group-data-horizontal/toggle-group:data-[spacing=0]:first:rounded-l-lg group-data-vertical/toggle-group:data-[spacing=0]:first:rounded-t-lg group-data-horizontal/toggle-group:data-[spacing=0]:last:rounded-r-lg group-data-vertical/toggle-group:data-[spacing=0]:last:rounded-b-lg shrink-0 focus:z-10 focus-visible:z-10 group-data-horizontal/toggle-group:data-[spacing=0]:data-[variant=outline]:border-l-0 group-data-vertical/toggle-group:data-[spacing=0]:data-[variant=outline]:border-t-0 group-data-horizontal/toggle-group:data-[spacing=0]:data-[variant=outline]:first:border-l group-data-vertical/toggle-group:data-[spacing=0]:data-[variant=outline]:first:border-t',
        'hover:text-foreground aria-pressed:bg-muted data-pressed:bg-muted focus-visible:border-ring focus-visible:ring-ring/50 gap-1 rounded-lg text-sm font-medium transition-all [&_svg:not([class*=size-])]:size-4 group/toggle hover:bg-muted inline-flex items-center justify-center whitespace-nowrap outline-none focus-visible:ring-3 disabled:pointer-events-none disabled:opacity-50 [&_svg]:pointer-events-none [&_svg]:shrink-0',
        'border-input hover:bg-muted border bg-transparent',
        'h-7 min-w-7 rounded-[min(var(--radius-md),12px)] px-2.5 text-[0.8rem] [&_svg:not([class*=size-])]:size-3.5',
        props.class,
      )}
    >
      {props.children}
    </KToggleGroup.Item>
  );
}
