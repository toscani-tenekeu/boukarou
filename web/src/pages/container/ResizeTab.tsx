import { CheckIcon, ExpandIcon, UndoIcon } from 'lucide-solid';
import { createSignal, Show } from 'solid-js';
import { Button } from '@/components/ui/button';
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card';
import { Field, FieldDescription, FieldLabel } from '@/components/ui/field';
import { Input } from '@/components/ui/input';
import { Spinner } from '@/components/ui/misc';
import { toast } from '@/components/ui/sonner';
import { api, messageOf, post } from '@/lib/api';
import { memory } from '@/lib/format';
import { t } from '@/lib/i18n';
import { user } from '@/lib/session';
import type { Detail, Limits, Usage } from '@/lib/types';

const clampInt = (value: string | number, min: number, max: number | null) => {
  const n = Math.round(Number(value) || min);
  return Math.max(min, max == null ? n : Math.min(n, max));
};
const room = (limit: number | null | undefined, used: number | undefined, current: number) =>
  limit == null || used == null ? null : limit - used + current;

export function ResizeTab(props: { d: Detail; onChanged: () => void }) {
  const inst = () => props.d.instance;
  const own = () => inst().userId === user()?.id;

  // Room comes from the owner's limits; an admin resizing someone else's container is checked by the server.
  const [overview, setOverview] = createSignal<{ usage: Usage; limits: Limits } | null>(null);
  if (own()) api<{ usage: Usage; limits: Limits }>('/api/overview').then(setOverview).catch(() => null);

  const [cpu, setCpu] = createSignal(inst().cpu);
  const [mem, setMem] = createSignal(inst().memoryMb);
  const [disk, setDisk] = createSignal(inst().diskGb);
  const [busy, setBusy] = createSignal(false);

  const maxCpu = () => (own() ? room(overview()?.limits.max_cpu, overview()?.usage.cpu, inst().cpu) : null);
  const maxMem = () => (own() ? room(overview()?.limits.max_memory_mb, overview()?.usage.memoryMb, inst().memoryMb) : null);
  const maxDisk = () => (own() ? room(overview()?.limits.max_disk_gb, overview()?.usage.diskGb, inst().diskGb) : null);
  const changed = () => cpu() !== inst().cpu || mem() !== inst().memoryMb || disk() !== inst().diskGb;

  function reset() {
    setCpu(inst().cpu);
    setMem(inst().memoryMb);
    setDisk(inst().diskGb);
  }

  async function apply() {
    setBusy(true);
    try {
      await post(`/api/instances/${inst().id}/resize`, { cpu: cpu(), memoryMb: mem(), diskGb: disk() });
      toast.success(t('Resources updated'));
      props.onChanged();
    } catch (failure) {
      toast.error(messageOf(failure));
    }
    setBusy(false);
  }

  return (
    <Card>
      <CardHeader>
        <CardTitle class="flex items-center gap-2">
          <ExpandIcon class="size-4" /> {t('Resize')}
        </CardTitle>
        <CardDescription>{t('CPU and memory change live, without a restart. Disk can only grow.')}</CardDescription>
      </CardHeader>
      <CardContent class="flex flex-col gap-5">
        <div class="grid gap-4 sm:grid-cols-3">
          <Field>
            <FieldLabel for="r-cpu">{t('vCPU')}</FieldLabel>
            <Input id="r-cpu" type="number" min="1" class="font-mono" value={cpu()} onValue={(v) => void setCpu(clampInt(v, 1, maxCpu()))} />
            <FieldDescription>{maxCpu() != null ? t('Up to {n}', { n: maxCpu()! }) : t('No limit')}</FieldDescription>
          </Field>
          <Field>
            <FieldLabel for="r-mem">{t('Memory (MB)')}</FieldLabel>
            <Input
              id="r-mem"
              type="number"
              min="128"
              step="256"
              class="font-mono"
              value={mem()}
              onValue={(v) => void setMem(clampInt(v, 128, maxMem()))}
            />
            <FieldDescription>{maxMem() != null ? t('Up to {n}', { n: memory(maxMem()!) }) : t('No limit')}</FieldDescription>
          </Field>
          <Field>
            <FieldLabel for="r-disk">{t('Disk (GB)')}</FieldLabel>
            <Input
              id="r-disk"
              type="number"
              min={inst().diskGb}
              step="5"
              class="font-mono"
              value={disk()}
              onValue={(v) => void setDisk(clampInt(v, inst().diskGb, maxDisk()))}
            />
            <FieldDescription>{maxDisk() != null ? t('Up to {n} GB', { n: maxDisk()! }) : t('No limit')}</FieldDescription>
          </Field>
        </div>
        <Show when={!props.d.diskQuotaEnforced}>
          <p class="text-muted-foreground text-sm">{t("This server's storage does not enforce disk sizes. The size is recorded but not applied.")}</p>
        </Show>
        <div class="flex gap-2">
          <Button disabled={!changed() || busy()} onClick={apply}>
            <Show when={busy()} fallback={<CheckIcon data-icon="inline-start" />}>
              <Spinner data-icon="inline-start" />
            </Show>{' '}
            {t('Apply')}
          </Button>
          <Show when={changed()}>
            <Button variant="ghost" onClick={reset}>
              <UndoIcon data-icon="inline-start" /> {t('Reset')}
            </Button>
          </Show>
        </div>
      </CardContent>
    </Card>
  );
}
