import { For, Show } from 'solid-js';
import { Checkbox } from '@/components/ui/checkbox';
import { Field, FieldDescription, FieldLabel } from '@/components/ui/field';
import { Input } from '@/components/ui/input';
import { t } from '@/lib/i18n';
import { LIMIT_FIELDS, type LimitDraft } from '@/lib/limits';

/** One field per limit; "Unlimited" empties it. */
export function LimitsEditor(props: { value: LimitDraft; onChange: (value: LimitDraft) => void }) {
  const set = (key: keyof LimitDraft, value: string) => props.onChange({ ...props.value, [key]: value });
  return (
    <div class="grid gap-x-6 gap-y-4 sm:grid-cols-2">
      <For each={LIMIT_FIELDS}>
        {(f) => (
          <Field>
            <div class="flex items-center justify-between gap-2">
              <FieldLabel for={`lim-${f.key}`}>
                {t(f.label)}
                <Show when={f.unit}>
                  <span class="text-muted-foreground font-normal"> ({f.unit})</span>
                </Show>
              </FieldLabel>
              <label class="text-muted-foreground flex items-center gap-1.5 text-xs">
                <Checkbox checked={props.value[f.key] === ''} onChange={(on) => set(f.key, on ? '' : '1')} />
                {t('Unlimited')}
              </label>
            </div>
            <Input
              id={`lim-${f.key}`}
              value={props.value[f.key]}
              class="font-mono"
              inputmode="numeric"
              disabled={props.value[f.key] === ''}
              placeholder={t('Unlimited')}
              onValue={(v) => {
                const digits = v.replace(/\D/g, '');
                set(f.key, digits);
                return digits;
              }}
            />
            <FieldDescription>{t(f.hint)}</FieldDescription>
          </Field>
        )}
      </For>
    </div>
  );
}
