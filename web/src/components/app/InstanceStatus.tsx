import { Badge } from '@/components/ui/badge';
import { t } from '@/lib/i18n';
import { cn } from '@/lib/utils';

const LABELS: Record<string, string> = {
  running: 'Running', stopped: 'Stopped', frozen: 'Frozen', failed: 'Failed', creating: 'Creating',
  reinstalling: 'Reinstalling', deleting: 'Deleting', unknown: 'Unknown',
};

export function InstanceStatus(props: { status: string; busy?: string | null }) {
  const working = () => !!props.busy || ['creating', 'reinstalling', 'deleting'].includes(props.status);
  const tone = () => {
    if (working()) return 'bg-amber-500';
    if (props.status === 'running') return 'bg-emerald-500';
    if (props.status === 'failed') return 'bg-destructive';
    if (props.status === 'frozen') return 'bg-sky-500';
    return 'bg-muted-foreground/50';
  };
  return (
    <Badge variant="outline" class="gap-1.5 font-normal">
      <span class={cn('size-1.5 rounded-full', tone(), working() && 'animate-pulse')} />
      {props.busy ? t('Working…') : t(LABELS[props.status] ?? 'Unknown')}
    </Badge>
  );
}
