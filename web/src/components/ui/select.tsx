import { Select as KSelect } from '@kobalte/core/select';
import { CheckIcon, ChevronDownIcon } from 'lucide-solid';
import { createMemo } from 'solid-js';
import { cn } from '@/lib/utils';

export type SelectOption = { value: string; label: string };

/** A single-choice select over a list of options (value + visible label). */
export function Select(props: { value: string; options: SelectOption[]; onChange: (value: string) => void; class?: string; 'aria-label'?: string }) {
  const selected = createMemo(() => props.options.find((o) => o.value === props.value) ?? null);
  return (
    <KSelect<SelectOption>
      options={props.options}
      optionValue="value"
      optionTextValue="label"
      value={selected()}
      onChange={(o) => o && props.onChange(o.value)}
      gutter={4}
      sameWidth
      itemComponent={(p) => (
        <KSelect.Item
          item={p.item}
          data-slot="select-item"
          class="focus:bg-accent focus:text-accent-foreground data-highlighted:bg-accent data-highlighted:text-accent-foreground gap-1.5 rounded-md py-1 pr-8 pl-1.5 text-sm [&_svg:not([class*=size-])]:size-4 relative flex w-full cursor-default items-center outline-hidden select-none data-disabled:pointer-events-none data-disabled:opacity-50 [&_svg]:pointer-events-none [&_svg]:shrink-0"
        >
          <span class="pointer-events-none absolute right-2 flex size-4 items-center justify-center">
            <KSelect.ItemIndicator>
              <CheckIcon class="pointer-events-none" />
            </KSelect.ItemIndicator>
          </span>
          <KSelect.ItemLabel>{p.item.rawValue.label}</KSelect.ItemLabel>
        </KSelect.Item>
      )}
    >
      <KSelect.Trigger
        data-slot="select-trigger"
        data-size="default"
        aria-label={props['aria-label']}
        class={cn(
          'border-input data-placeholder-shown:text-muted-foreground dark:bg-input/30 dark:hover:bg-input/50 focus-visible:border-ring focus-visible:ring-ring/50 gap-1.5 rounded-lg border bg-transparent py-2 pr-2 pl-2.5 text-sm transition-colors select-none focus-visible:ring-3 data-[size=default]:h-8 [&_svg:not([class*=size-])]:size-4 flex w-fit items-center justify-between whitespace-nowrap outline-none disabled:cursor-not-allowed disabled:opacity-50 [&_svg]:pointer-events-none [&_svg]:shrink-0',
          props.class,
        )}
      >
        <KSelect.Value<SelectOption> data-slot="select-value" class="line-clamp-1 flex items-center gap-1.5 text-left">
          {(state) => state.selectedOption()?.label}
        </KSelect.Value>
        <KSelect.Icon>
          <ChevronDownIcon class="text-muted-foreground size-4 pointer-events-none" />
        </KSelect.Icon>
      </KSelect.Trigger>
      <KSelect.Portal>
        <KSelect.Content
          data-slot="select-content"
          class="bg-popover text-popover-foreground data-open:animate-in data-closed:animate-out data-closed:fade-out-0 data-open:fade-in-0 data-closed:zoom-out-95 data-open:zoom-in-95 ring-foreground/10 min-w-36 rounded-lg shadow-md ring-1 duration-100 relative z-50 max-h-(--kb-popper-content-available-height) origin-(--kb-select-content-transform-origin) overflow-x-hidden overflow-y-auto"
        >
          <KSelect.Listbox class="p-1 outline-none" />
        </KSelect.Content>
      </KSelect.Portal>
    </KSelect>
  );
}
