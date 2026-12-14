import { splitProps, type JSX } from 'solid-js';
import { cn } from '@/lib/utils';
import { slotted } from './card';

const VARIANTS = {
  default: 'bg-card text-card-foreground',
  destructive: 'text-destructive bg-card *:data-[slot=alert-description]:text-destructive/90 *:[svg]:text-current',
};

export function Alert(props: JSX.HTMLAttributes<HTMLDivElement> & { variant?: keyof typeof VARIANTS }) {
  const [local, rest] = splitProps(props, ['class', 'variant']);
  return (
    <div
      data-slot="alert"
      role="alert"
      class={cn(
        'grid gap-0.5 rounded-lg border px-2.5 py-2 text-left text-sm has-data-[slot=alert-action]:relative has-data-[slot=alert-action]:pr-18 has-[>svg]:grid-cols-[auto_1fr] has-[>svg]:gap-x-2 *:[svg]:row-span-2 *:[svg]:translate-y-0.5 *:[svg]:text-current *:[svg:not([class*=size-])]:size-4 group/alert relative w-full',
        VARIANTS[local.variant ?? 'default'],
        local.class,
      )}
      {...rest}
    />
  );
}

export const AlertTitle = slotted(
  'alert-title',
  'font-medium group-has-[>svg]/alert:col-start-2 [&_a]:underline [&_a]:underline-offset-3 [&_a]:hover:text-foreground',
);
export const AlertDescription = slotted(
  'alert-description',
  'text-muted-foreground text-sm text-balance md:text-pretty [&_p:not(:last-child)]:mb-4 [&_a]:underline [&_a]:underline-offset-3 [&_a]:hover:text-foreground',
);
