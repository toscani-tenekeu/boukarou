import { splitProps, type JSX } from 'solid-js';
import { cn } from '@/lib/utils';

type DivProps = JSX.HTMLAttributes<HTMLDivElement>;

/** A div with a data-slot and default classes that a `class` prop extends or overrides. */
export function slotted(slot: string, base: string) {
  return (props: DivProps) => {
    const [local, rest] = splitProps(props, ['class']);
    return <div data-slot={slot} class={cn(base, local.class)} {...rest} />;
  };
}

export function Card(props: DivProps & { size?: 'default' | 'sm' }) {
  const [local, rest] = splitProps(props, ['class', 'size']);
  return (
    <div
      data-slot="card"
      data-size={local.size ?? 'default'}
      class={cn(
        'ring-foreground/10 bg-card text-card-foreground gap-4 overflow-hidden rounded-xl py-4 text-sm ring-1 has-data-[slot=card-footer]:pb-0 has-[>img:first-child]:pt-0 data-[size=sm]:gap-3 data-[size=sm]:py-3 data-[size=sm]:has-data-[slot=card-footer]:pb-0 *:[img:first-child]:rounded-t-xl *:[img:last-child]:rounded-b-xl group/card flex flex-col',
        local.class,
      )}
      {...rest}
    />
  );
}

export const CardHeader = slotted(
  'card-header',
  'gap-1 rounded-t-xl px-4 group-data-[size=sm]/card:px-3 [.border-b]:pb-4 group-data-[size=sm]/card:[.border-b]:pb-3 group/card-header @container/card-header grid auto-rows-min items-start has-data-[slot=card-action]:grid-cols-[1fr_auto] has-data-[slot=card-description]:grid-rows-[auto_auto]',
);
export const CardTitle = slotted('card-title', 'text-base leading-snug font-medium group-data-[size=sm]/card:text-sm');
export const CardDescription = slotted('card-description', 'text-muted-foreground text-sm');
export const CardAction = slotted('card-action', 'col-start-2 row-span-2 row-start-1 self-start justify-self-end');
export const CardContent = slotted('card-content', 'px-4 group-data-[size=sm]/card:px-3');
export const CardFooter = slotted(
  'card-footer',
  'bg-muted/50 rounded-b-xl border-t p-4 group-data-[size=sm]/card:p-3 flex items-center',
);
