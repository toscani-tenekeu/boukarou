// Small presentational primitives: spinner, skeleton, progress, separator, empty state, table.
import { LoaderCircleIcon } from 'lucide-solid';
import { splitProps, type JSX } from 'solid-js';
import { cn } from '@/lib/utils';
import { slotted } from './card';

export function Spinner(props: { class?: string; 'data-icon'?: string }) {
  return (
    <LoaderCircleIcon role="status" aria-label="Loading" data-icon={props['data-icon']} class={cn('size-4 animate-spin', props.class)} />
  );
}

export const Skeleton = slotted('skeleton', 'bg-muted rounded-md animate-pulse');

/** A thin bar filled to `value` percent. */
export function Progress(props: { value: number; class?: string }) {
  return (
    <div
      data-slot="progress"
      role="progressbar"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={props.value}
      class={cn('bg-muted h-1 rounded-full relative flex w-full items-center overflow-x-hidden', props.class)}
    >
      <div
        data-slot="progress-indicator"
        class="bg-primary size-full flex-1 transition-all"
        style={{ transform: `translateX(-${100 - (props.value || 0)}%)` }}
      />
    </div>
  );
}

export function Separator(props: { orientation?: 'horizontal' | 'vertical'; class?: string }) {
  return (
    <div
      data-slot="separator"
      role="none"
      data-orientation={props.orientation ?? 'horizontal'}
      class={cn(
        'shrink-0 bg-border data-[orientation=horizontal]:h-px data-[orientation=horizontal]:w-full data-[orientation=vertical]:w-px data-[orientation=vertical]:self-stretch',
        props.class,
      )}
    />
  );
}

export const Empty = slotted(
  'empty',
  'gap-4 rounded-xl border-dashed p-6 flex w-full min-w-0 flex-1 flex-col items-center justify-center text-center text-balance',
);
export const EmptyHeader = slotted('empty-header', 'gap-2 flex max-w-sm flex-col items-center');
export const EmptyTitle = slotted('empty-title', 'text-sm font-medium tracking-tight');
export const EmptyContent = slotted('empty-content', 'gap-2.5 text-sm flex w-full max-w-sm min-w-0 flex-col items-center text-balance');
export function EmptyDescription(props: JSX.HTMLAttributes<HTMLParagraphElement>) {
  const [local, rest] = splitProps(props, ['class']);
  return (
    <p
      data-slot="empty-description"
      class={cn('text-sm/relaxed text-muted-foreground [&>a]:underline [&>a]:underline-offset-4 [&>a:hover]:text-primary', local.class)}
      {...rest}
    />
  );
}

export function Table(props: JSX.HTMLAttributes<HTMLTableElement>) {
  const [local, rest] = splitProps(props, ['class']);
  return (
    <div data-slot="table-container" class="relative w-full overflow-x-auto">
      <table data-slot="table" class={cn('w-full caption-bottom text-sm', local.class)} {...rest} />
    </div>
  );
}
export function TableHeader(props: JSX.HTMLAttributes<HTMLTableSectionElement>) {
  const [local, rest] = splitProps(props, ['class']);
  return <thead data-slot="table-header" class={cn('[&_tr]:border-b', local.class)} {...rest} />;
}
export function TableBody(props: JSX.HTMLAttributes<HTMLTableSectionElement>) {
  const [local, rest] = splitProps(props, ['class']);
  return <tbody data-slot="table-body" class={cn('[&_tr:last-child]:border-0', local.class)} {...rest} />;
}
export function TableRow(props: JSX.HTMLAttributes<HTMLTableRowElement>) {
  const [local, rest] = splitProps(props, ['class']);
  return (
    <tr
      data-slot="table-row"
      class={cn('hover:bg-muted/50 data-[state=selected]:bg-muted border-b transition-colors has-aria-expanded:bg-muted/50', local.class)}
      {...rest}
    />
  );
}
export function TableHead(props: JSX.ThHTMLAttributes<HTMLTableCellElement>) {
  const [local, rest] = splitProps(props, ['class']);
  return (
    <th
      data-slot="table-head"
      class={cn('text-foreground h-10 px-2 text-left align-middle font-medium whitespace-nowrap [&:has([role=checkbox])]:pr-0', local.class)}
      {...rest}
    />
  );
}
export function TableCell(props: JSX.TdHTMLAttributes<HTMLTableCellElement>) {
  const [local, rest] = splitProps(props, ['class']);
  return (
    <td data-slot="table-cell" class={cn('p-2 align-middle whitespace-nowrap [&:has([role=checkbox])]:pr-0', local.class)} {...rest} />
  );
}
