import { CpuIcon, HardDriveIcon, MemoryStickIcon } from 'lucide-solid';
import { memory } from '@/lib/format';
import { cn } from '@/lib/utils';

// Each resource stands on its own, set apart by an icon and spacing rather than a separator.
export function Specs(props: { cpu: number; memoryMb: number; diskGb: number; class?: string }) {
  return (
    <span class={cn('inline-flex flex-wrap items-center gap-x-3 gap-y-1 font-mono', props.class)}>
      <span class="inline-flex items-center gap-1">
        <CpuIcon class="size-3.5 opacity-60" />
        {props.cpu} vCPU
      </span>
      <span class="inline-flex items-center gap-1">
        <MemoryStickIcon class="size-3.5 opacity-60" />
        {memory(props.memoryMb)}
      </span>
      <span class="inline-flex items-center gap-1">
        <HardDriveIcon class="size-3.5 opacity-60" />
        {props.diskGb} GB
      </span>
    </span>
  );
}
