import { splitProps, type JSX } from 'solid-js';
import { cn } from '@/lib/utils';

export const INPUT_CLASS =
  'dark:bg-input/30 border-input focus-visible:border-ring focus-visible:ring-ring/50 aria-invalid:ring-destructive/20 dark:aria-invalid:ring-destructive/40 aria-invalid:border-destructive dark:aria-invalid:border-destructive/50 disabled:bg-input/50 dark:disabled:bg-input/80 h-8 rounded-lg border bg-transparent px-2.5 py-1 text-base transition-colors file:h-6 file:text-sm file:font-medium focus-visible:ring-3 aria-invalid:ring-3 md:text-sm w-full min-w-0 outline-none file:inline-flex file:border-0 file:bg-transparent file:text-foreground placeholder:text-muted-foreground disabled:pointer-events-none disabled:cursor-not-allowed disabled:opacity-50';

/**
 * A text input. Bind it with `value` and `onValue` (the new text on every keystroke); `onValue` may return
 * a cleaned-up value (digits only, lowercase…) and the field then shows that instead of what was typed.
 */
export type InputProps = Omit<JSX.InputHTMLAttributes<HTMLInputElement>, 'value'> & {
  value?: string | number;
  onValue?: (value: string) => string | number | void;
};

export function Input(props: InputProps) {
  const [local, rest] = splitProps(props, ['class', 'onValue', 'value']);
  return (
    <input
      data-slot="input"
      class={cn(INPUT_CLASS, local.class)}
      value={local.value ?? ''}
      onInput={(e) => {
        const shown = local.onValue?.(e.currentTarget.value);
        if (shown !== undefined && String(shown) !== e.currentTarget.value) e.currentTarget.value = String(shown);
      }}
      {...rest}
    />
  );
}

export function Textarea(props: Omit<JSX.TextareaHTMLAttributes<HTMLTextAreaElement>, 'value'> & { value?: string; onValue?: (value: string) => void }) {
  const [local, rest] = splitProps(props, ['class', 'onValue', 'value']);
  return (
    <textarea
      data-slot="textarea"
      class={cn(
        'border-input dark:bg-input/30 focus-visible:border-ring focus-visible:ring-ring/50 aria-invalid:ring-destructive/20 dark:aria-invalid:ring-destructive/40 aria-invalid:border-destructive dark:aria-invalid:border-destructive/50 disabled:bg-input/50 dark:disabled:bg-input/80 rounded-lg border bg-transparent px-2.5 py-2 text-base transition-colors focus-visible:ring-3 aria-invalid:ring-3 md:text-sm flex field-sizing-content min-h-16 w-full outline-none placeholder:text-muted-foreground disabled:cursor-not-allowed disabled:opacity-50',
        local.class,
      )}
      value={local.value ?? ''}
      onInput={(e) => local.onValue?.(e.currentTarget.value)}
      {...rest}
    />
  );
}

export function InputGroup(props: JSX.HTMLAttributes<HTMLDivElement>) {
  const [local, rest] = splitProps(props, ['class']);
  return (
    <div
      data-slot="input-group"
      role="group"
      class={cn(
        'border-input dark:bg-input/30 has-[[data-slot=input-group-control]:focus-visible]:border-ring has-[[data-slot=input-group-control]:focus-visible]:ring-ring/50 has-[[data-slot][aria-invalid=true]]:ring-destructive/20 has-[[data-slot][aria-invalid=true]]:border-destructive dark:has-[[data-slot][aria-invalid=true]]:ring-destructive/40 has-disabled:bg-input/50 dark:has-disabled:bg-input/80 h-8 rounded-lg border transition-colors has-disabled:opacity-50 has-[[data-slot=input-group-control]:focus-visible]:ring-3 has-[[data-slot][aria-invalid=true]]:ring-3 has-[>[data-align=inline-end]]:[&>input]:pr-1.5 has-[>[data-align=inline-start]]:[&>input]:pl-1.5 group/input-group relative flex w-full min-w-0 items-center outline-none has-[>textarea]:h-auto',
        local.class,
      )}
      {...rest}
    />
  );
}

/** An icon or text inside an InputGroup; clicking it focuses the input. */
export function InputGroupAddon(props: JSX.HTMLAttributes<HTMLDivElement> & { align?: 'inline-start' | 'inline-end' }) {
  const [local, rest] = splitProps(props, ['class', 'align']);
  const align = () => local.align ?? 'inline-start';
  return (
    <div
      role="group"
      data-slot="input-group-addon"
      data-align={align()}
      class={cn(
        'text-muted-foreground h-auto gap-2 py-1.5 text-sm font-medium group-data-[disabled=true]/input-group:opacity-50 [&>kbd]:rounded-[calc(var(--radius)-5px)] [&>svg:not([class*=size-])]:size-4 flex cursor-text items-center justify-center select-none',
        align() === 'inline-start'
          ? 'pl-2 has-[>button]:ml-[-0.3rem] has-[>kbd]:ml-[-0.15rem] order-first'
          : 'pr-2 has-[>button]:mr-[-0.3rem] has-[>kbd]:mr-[-0.15rem] order-last',
        local.class,
      )}
      onClick={(e) => {
        if ((e.target as HTMLElement).closest('button')) return;
        e.currentTarget.parentElement?.querySelector<HTMLElement>('input, textarea')?.focus();
      }}
      {...rest}
    />
  );
}

export function InputGroupInput(props: InputProps) {
  const [local, rest] = splitProps(props, ['class']);
  return (
    <Input
      data-slot="input-group-control"
      class={cn(
        'rounded-none border-0 bg-transparent shadow-none ring-0 focus-visible:ring-0 disabled:bg-transparent aria-invalid:ring-0 dark:bg-transparent dark:disabled:bg-transparent flex-1',
        local.class,
      )}
      {...rest}
    />
  );
}
