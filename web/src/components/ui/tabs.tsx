import { Tabs as KTabs } from '@kobalte/core/tabs';
import { splitProps, type JSX } from 'solid-js';
import { cn } from '@/lib/utils';

export function Tabs(props: { value: string; onChange: (value: string) => void; class?: string; children: JSX.Element }) {
  return (
    <KTabs
      data-slot="tabs"
      value={props.value}
      onChange={props.onChange}
      class={cn('gap-2 group/tabs flex data-horizontal:flex-col', props.class)}
    >
      {props.children}
    </KTabs>
  );
}

export function TabsList(props: { class?: string; children: JSX.Element }) {
  return (
    <KTabs.List
      data-slot="tabs-list"
      data-variant="default"
      class={cn(
        'rounded-lg p-0.75 group-data-horizontal/tabs:h-8 data-[variant=line]:rounded-none group/tabs-list inline-flex w-fit items-center justify-center text-muted-foreground group-data-vertical/tabs:h-fit group-data-vertical/tabs:flex-col bg-muted',
        props.class,
      )}
    >
      {props.children}
    </KTabs.List>
  );
}

export function TabsTrigger(props: { value: string; class?: string; children: JSX.Element } & JSX.HTMLAttributes<HTMLButtonElement>) {
  const [local, rest] = splitProps(props, ['value', 'class', 'children']);
  return (
    <KTabs.Trigger
      data-slot="tabs-trigger"
      value={local.value}
      class={cn(
        'gap-1.5 rounded-md border border-transparent px-1.5 py-0.5 text-sm font-medium group-data-[variant=default]/tabs-list:data-active:shadow-sm group-data-[variant=line]/tabs-list:data-active:shadow-none [&_svg:not([class*=size-])]:size-4 has-data-[icon=inline-end]:pr-1 has-data-[icon=inline-start]:pl-1 relative inline-flex h-[calc(100%-1px)] flex-1 items-center justify-center whitespace-nowrap text-foreground/60 transition-all group-data-vertical/tabs:w-full group-data-vertical/tabs:justify-start hover:text-foreground focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 focus-visible:outline-1 focus-visible:outline-ring disabled:pointer-events-none disabled:opacity-50 dark:text-muted-foreground dark:hover:text-foreground [&_svg]:pointer-events-none [&_svg]:shrink-0',
        'data-active:bg-background data-active:text-foreground dark:data-active:border-input dark:data-active:bg-input/30 dark:data-active:text-foreground',
        local.class,
      )}
      {...rest}
    >
      {local.children}
    </KTabs.Trigger>
  );
}
