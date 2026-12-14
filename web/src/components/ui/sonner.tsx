import { CircleCheckIcon, InfoIcon, LoaderCircleIcon, OctagonXIcon, TriangleAlertIcon } from 'lucide-solid';
import { Toaster as Sonner } from 'solid-sonner';
import { mode } from '@/lib/theme';

export { toast } from 'solid-sonner';

/** Toasts at the bottom right, in the theme's colours, with coloured success and error toasts. */
export function Toaster() {
  return (
    <Sonner
      class="toaster group"
      theme={mode()}
      position="bottom-right"
      richColors
      style={{
        '--normal-bg': 'var(--popover)',
        '--normal-text': 'var(--popover-foreground)',
        '--normal-border': 'var(--border)',
        '--border-radius': 'var(--radius)',
      }}
      toastOptions={{ classes: { toast: 'rounded-2xl' } }}
      icons={{
        success: <CircleCheckIcon class="size-4" />,
        info: <InfoIcon class="size-4" />,
        warning: <TriangleAlertIcon class="size-4" />,
        error: <OctagonXIcon class="size-4" />,
        loading: <LoaderCircleIcon class="size-4 animate-spin" />,
      }}
    />
  );
}
