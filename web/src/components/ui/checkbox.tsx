import { Checkbox as KCheckbox } from '@kobalte/core/checkbox';
import { Switch as KSwitch } from '@kobalte/core/switch';
import { CheckIcon } from 'lucide-solid';
import { cn } from '@/lib/utils';

export function Checkbox(props: { checked: boolean; onChange: (checked: boolean) => void; class?: string; 'aria-label'?: string }) {
  return (
    <KCheckbox data-slot="checkbox" checked={props.checked} onChange={props.onChange} class="inline-flex">
      <KCheckbox.Input class="peer" aria-label={props['aria-label']} />
      <KCheckbox.Control
        class={cn(
          'border-input dark:bg-input/30 data-checked:bg-primary data-checked:text-primary-foreground dark:data-checked:bg-primary data-checked:border-primary peer-focus-visible:border-ring peer-focus-visible:ring-ring/50 flex size-4 items-center justify-center rounded-[4px] border transition-colors group-has-disabled/field:opacity-50 peer-focus-visible:ring-3 relative shrink-0 outline-none after:absolute after:-inset-x-3 after:-inset-y-2 data-disabled:cursor-not-allowed data-disabled:opacity-50',
          props.class,
        )}
      >
        <KCheckbox.Indicator data-slot="checkbox-indicator" class="[&>svg]:size-3.5 grid place-content-center text-current transition-none">
          <CheckIcon />
        </KCheckbox.Indicator>
      </KCheckbox.Control>
    </KCheckbox>
  );
}

export function Switch(props: { checked: boolean; onChange: (checked: boolean) => void; class?: string }) {
  const unchecked = () => (props.checked ? undefined : '');
  return (
    <KSwitch data-slot="switch" checked={props.checked} onChange={props.onChange} class="inline-flex">
      <KSwitch.Input class="peer" />
      <KSwitch.Control
        data-size="default"
        data-unchecked={unchecked()}
        class={cn(
          'data-checked:bg-primary data-unchecked:bg-input peer-focus-visible:border-ring peer-focus-visible:ring-ring/50 dark:data-unchecked:bg-input/80 shrink-0 rounded-full border border-transparent peer-focus-visible:ring-3 data-[size=default]:h-[18.4px] data-[size=default]:w-8 group/switch relative inline-flex items-center transition-all outline-none after:absolute after:-inset-x-3 after:-inset-y-2 data-disabled:cursor-not-allowed data-disabled:opacity-50',
          props.class,
        )}
      >
        <KSwitch.Thumb
          data-slot="switch-thumb"
          data-unchecked={unchecked()}
          class="bg-background dark:data-unchecked:bg-foreground dark:data-checked:bg-primary-foreground rounded-full group-data-[size=default]/switch:size-4 group-data-[size=default]/switch:data-checked:translate-x-[calc(100%-2px)] group-data-[size=default]/switch:data-unchecked:translate-x-0 pointer-events-none block ring-0 transition-transform"
        />
      </KSwitch.Control>
    </KSwitch>
  );
}
