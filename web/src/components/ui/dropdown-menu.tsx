import { DropdownMenu as KDropdownMenu } from '@kobalte/core/dropdown-menu';
import { splitProps, type ComponentProps, type JSX } from 'solid-js';
import { cn } from '@/lib/utils';

export function DropdownMenu(props: ComponentProps<typeof KDropdownMenu>) {
  return <KDropdownMenu gutter={4} {...props} />;
}

/** The element that opens the menu. Pass `as` to render another component (it receives the trigger's props). */
export const DropdownMenuTrigger = KDropdownMenu.Trigger;

export function DropdownMenuContent(props: { class?: string; children: JSX.Element }) {
  return (
    <KDropdownMenu.Portal>
      <KDropdownMenu.Content
        data-slot="dropdown-menu-content"
        class={cn(
          'data-open:animate-in data-closed:animate-out data-closed:fade-out-0 data-open:fade-in-0 data-closed:zoom-out-95 data-open:zoom-in-95 ring-foreground/10 bg-popover text-popover-foreground min-w-32 rounded-lg p-1 shadow-md ring-1 duration-100 z-50 max-h-(--kb-popper-content-available-height) origin-(--kb-menu-content-transform-origin) overflow-x-hidden overflow-y-auto outline-none',
          props.class,
        )}
      >
        {props.children}
      </KDropdownMenu.Content>
    </KDropdownMenu.Portal>
  );
}

type ItemProps = Omit<ComponentProps<typeof KDropdownMenu.Item>, 'class'> & { class?: string; variant?: 'default' | 'destructive' };

export function DropdownMenuItem(props: ItemProps) {
  const [local, rest] = splitProps(props, ['class', 'variant']);
  return (
    <KDropdownMenu.Item
      data-slot="dropdown-menu-item"
      data-variant={local.variant ?? 'default'}
      class={cn(
        'focus:bg-accent focus:text-accent-foreground data-highlighted:bg-accent data-highlighted:text-accent-foreground data-[variant=destructive]:text-destructive data-[variant=destructive]:focus:bg-destructive/10 dark:data-[variant=destructive]:focus:bg-destructive/20 data-[variant=destructive]:focus:text-destructive data-[variant=destructive]:*:[svg]:text-destructive gap-1.5 rounded-md px-1.5 py-1 text-sm [&_svg:not([class*=size-])]:size-4 group/dropdown-menu-item relative flex cursor-default items-center outline-hidden select-none data-disabled:pointer-events-none data-disabled:opacity-50 [&_svg]:pointer-events-none [&_svg]:shrink-0',
        local.class,
      )}
      {...rest}
    />
  );
}

export function DropdownMenuLabel(props: { class?: string; children: JSX.Element }) {
  // A plain label: Kobalte's GroupLabel must sit inside a Group.
  return <div data-slot="dropdown-menu-label" class={cn('text-muted-foreground px-1.5 py-1 text-xs font-medium', props.class)}>{props.children}</div>;
}

export function DropdownMenuSeparator(props: { class?: string }) {
  return <KDropdownMenu.Separator data-slot="dropdown-menu-separator" class={cn('bg-border -mx-1 my-1 h-px border-none', props.class)} />;
}
