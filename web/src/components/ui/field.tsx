import { splitProps, type JSX } from 'solid-js';
import { cn } from '@/lib/utils';
import { slotted } from './card';

export function Field(props: JSX.HTMLAttributes<HTMLDivElement> & { orientation?: 'vertical' | 'horizontal' }) {
  const [local, rest] = splitProps(props, ['class', 'orientation']);
  return (
    <div
      role="group"
      data-slot="field"
      data-orientation={local.orientation ?? 'vertical'}
      class={cn(
        'data-[invalid=true]:text-destructive gap-2 group/field flex w-full',
        (local.orientation ?? 'vertical') === 'vertical'
          ? 'flex-col *:w-full [&>.sr-only]:w-auto'
          : 'flex-row items-center has-[>[data-slot=field-content]]:items-start *:data-[slot=field-label]:flex-auto',
        local.class,
      )}
      {...rest}
    />
  );
}

export const FieldGroup = slotted(
  'field-group',
  'gap-5 data-[slot=checkbox-group]:gap-3 *:data-[slot=field-group]:gap-4 group/field-group @container/field-group flex w-full flex-col',
);

export const LABEL_CLASS =
  'gap-2 text-sm leading-none font-medium group-data-[disabled=true]:opacity-50 peer-disabled:opacity-50 flex items-center select-none group-data-[disabled=true]:pointer-events-none peer-disabled:cursor-not-allowed';

export function Label(props: JSX.LabelHTMLAttributes<HTMLLabelElement>) {
  const [local, rest] = splitProps(props, ['class']);
  return <label data-slot="label" class={cn(LABEL_CLASS, local.class)} {...rest} />;
}

export function FieldLabel(props: JSX.LabelHTMLAttributes<HTMLLabelElement>) {
  const [local, rest] = splitProps(props, ['class']);
  return (
    <label
      data-slot="field-label"
      class={cn(
        LABEL_CLASS,
        'has-data-checked:bg-primary/5 has-data-checked:border-primary/30 dark:has-data-checked:border-primary/20 dark:has-data-checked:bg-primary/10 gap-2 group-data-[disabled=true]/field:opacity-50 has-[>[data-slot=field]]:rounded-lg has-[>[data-slot=field]]:border *:data-[slot=field]:p-2.5 group/field-label peer/field-label flex w-fit leading-snug',
        'has-[>[data-slot=field]]:w-full has-[>[data-slot=field]]:flex-col',
        local.class,
      )}
      {...rest}
    />
  );
}

export function FieldDescription(props: JSX.HTMLAttributes<HTMLParagraphElement>) {
  const [local, rest] = splitProps(props, ['class']);
  return (
    <p
      data-slot="field-description"
      class={cn(
        'text-muted-foreground text-left text-sm [[data-variant=legend]+&]:-mt-1.5 leading-normal font-normal group-has-data-horizontal/field:text-balance',
        'last:mt-0 nth-last-2:-mt-1',
        '[&>a]:underline [&>a]:underline-offset-4 [&>a:hover]:text-primary',
        local.class,
      )}
      {...rest}
    />
  );
}

export function FieldError(props: JSX.HTMLAttributes<HTMLDivElement>) {
  const [local, rest] = splitProps(props, ['class']);
  return <div role="alert" data-slot="field-error" class={cn('text-destructive text-sm font-normal', local.class)} {...rest} />;
}
