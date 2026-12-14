// Dialog, alert dialog and sheet (a dialog that slides in from a side), on Kobalte's dialog primitives.
import { AlertDialog as KAlertDialog } from '@kobalte/core/alert-dialog';
import { Dialog as KDialog } from '@kobalte/core/dialog';
import { XIcon } from 'lucide-solid';
import { Show, splitProps, type JSX } from 'solid-js';
import { cn } from '@/lib/utils';
import { buttonVariants, type ButtonSize, type ButtonVariant } from './button';
import { slotted } from './card';

type RootProps = { open: boolean; onOpenChange: (open: boolean) => void; children: JSX.Element };
type ContentProps = {
  class?: string;
  style?: JSX.CSSProperties;
  children: JSX.Element;
  /** The X in the corner (on by default). */
  showCloseButton?: boolean;
  /** Called on a click or focus outside; call preventDefault() to keep the dialog open. */
  onInteractOutside?: (event: Event) => void;
};

const OVERLAY =
  'data-open:animate-in data-closed:animate-out data-closed:fade-out-0 data-open:fade-in-0 bg-black/10 duration-100 supports-backdrop-filter:backdrop-blur-xs fixed inset-0 isolate z-50';

export function Dialog(props: RootProps) {
  return <KDialog open={props.open} onOpenChange={props.onOpenChange}>{props.children}</KDialog>;
}

export function DialogContent(props: ContentProps) {
  return (
    <KDialog.Portal>
      <KDialog.Overlay data-slot="dialog-overlay" class={OVERLAY} />
      <KDialog.Content
        data-slot="dialog-content"
        onInteractOutside={props.onInteractOutside}
        style={props.style}
        class={cn(
          'bg-popover text-popover-foreground data-open:animate-in data-closed:animate-out data-closed:fade-out-0 data-open:fade-in-0 data-closed:zoom-out-95 data-open:zoom-in-95 ring-foreground/10 grid max-w-[calc(100%-2rem)] gap-4 rounded-xl p-4 text-sm ring-1 duration-100 sm:max-w-sm fixed top-1/2 left-1/2 z-50 w-full -translate-x-1/2 -translate-y-1/2 outline-none',
          props.class,
        )}
      >
        {props.children}
        <Show when={props.showCloseButton ?? true}>
          <KDialog.CloseButton data-slot="dialog-close" class={buttonVariants({ variant: 'ghost', size: 'icon-sm', class: 'absolute top-2 right-2' })}>
            <XIcon />
            <span class="sr-only">Close</span>
          </KDialog.CloseButton>
        </Show>
      </KDialog.Content>
    </KDialog.Portal>
  );
}

export const DialogHeader = slotted('dialog-header', 'gap-2 flex flex-col');
export const DialogFooter = slotted(
  'dialog-footer',
  'bg-muted/50 -mx-4 -mb-4 rounded-b-xl border-t p-4 flex flex-col-reverse gap-2 sm:flex-row sm:justify-end',
);
export function DialogTitle(props: { class?: string; children: JSX.Element }) {
  return (
    <KDialog.Title data-slot="dialog-title" class={cn('text-base leading-none font-medium', props.class)}>
      {props.children}
    </KDialog.Title>
  );
}
export function DialogDescription(props: { class?: string; children: JSX.Element }) {
  return (
    <KDialog.Description
      data-slot="dialog-description"
      class={cn('text-muted-foreground *:[a]:hover:text-foreground text-sm *:[a]:underline *:[a]:underline-offset-3', props.class)}
    >
      {props.children}
    </KDialog.Description>
  );
}

export function AlertDialog(props: RootProps) {
  return <KAlertDialog open={props.open} onOpenChange={props.onOpenChange}>{props.children}</KAlertDialog>;
}

export function AlertDialogContent(props: { class?: string; children: JSX.Element }) {
  return (
    <KAlertDialog.Portal>
      <KAlertDialog.Overlay data-slot="alert-dialog-overlay" class={OVERLAY} />
      <KAlertDialog.Content
        data-slot="alert-dialog-content"
        data-size="default"
        class={cn(
          'data-open:animate-in data-closed:animate-out data-closed:fade-out-0 data-open:fade-in-0 data-closed:zoom-out-95 data-open:zoom-in-95 bg-popover text-popover-foreground ring-foreground/10 gap-4 rounded-xl p-4 ring-1 duration-100 data-[size=default]:max-w-xs data-[size=sm]:max-w-xs data-[size=default]:sm:max-w-sm group/alert-dialog-content fixed top-1/2 left-1/2 z-50 grid w-full -translate-x-1/2 -translate-y-1/2 outline-none',
          props.class,
        )}
      >
        {props.children}
      </KAlertDialog.Content>
    </KAlertDialog.Portal>
  );
}

export const AlertDialogHeader = slotted(
  'alert-dialog-header',
  'grid grid-rows-[auto_1fr] place-items-center gap-1.5 text-center sm:group-data-[size=default]/alert-dialog-content:place-items-start sm:group-data-[size=default]/alert-dialog-content:text-left',
);
export const AlertDialogFooter = slotted(
  'alert-dialog-footer',
  'bg-muted/50 -mx-4 -mb-4 rounded-b-xl border-t p-4 flex flex-col-reverse gap-2 sm:flex-row sm:justify-end',
);
export function AlertDialogTitle(props: { class?: string; children: JSX.Element }) {
  return (
    <KAlertDialog.Title data-slot="alert-dialog-title" class={cn('text-base font-medium', props.class)}>
      {props.children}
    </KAlertDialog.Title>
  );
}
export function AlertDialogDescription(props: { class?: string; children: JSX.Element }) {
  return (
    <KAlertDialog.Description
      data-slot="alert-dialog-description"
      class={cn('text-muted-foreground *:[a]:hover:text-foreground text-sm text-balance md:text-pretty *:[a]:underline *:[a]:underline-offset-3', props.class)}
    >
      {props.children}
    </KAlertDialog.Description>
  );
}
/** Closes the alert dialog; looks like an outline button. */
export function AlertDialogCancel(props: { variant?: ButtonVariant; size?: ButtonSize; class?: string; disabled?: boolean; children: JSX.Element }) {
  return (
    <KAlertDialog.CloseButton
      data-slot="alert-dialog-cancel"
      disabled={props.disabled}
      class={buttonVariants({ variant: props.variant ?? 'outline', size: props.size, class: props.class })}
    >
      {props.children}
    </KAlertDialog.CloseButton>
  );
}

export function Sheet(props: RootProps) {
  return <KDialog open={props.open} onOpenChange={props.onOpenChange}>{props.children}</KDialog>;
}

export function SheetContent(props: ContentProps & { side?: 'top' | 'right' | 'bottom' | 'left' } & Omit<JSX.HTMLAttributes<HTMLDivElement>, 'children' | 'style'>) {
  const [local, rest] = splitProps(props, ['class', 'children', 'side', 'showCloseButton', 'onInteractOutside', 'style']);
  return (
    <KDialog.Portal>
      <KDialog.Overlay
        data-slot="sheet-overlay"
        class="bg-black/10 supports-backdrop-filter:backdrop-blur-xs fixed inset-0 z-50 duration-100 data-open:animate-in data-open:fade-in-0 data-closed:animate-out data-closed:fade-out-0"
      />
      <KDialog.Content
        data-slot="sheet-content"
        data-side={local.side ?? 'right'}
        style={local.style}
        onInteractOutside={local.onInteractOutside}
        class={cn(
          'bg-popover text-popover-foreground fixed z-50 flex flex-col gap-4 bg-clip-padding text-sm shadow-lg transition duration-200 ease-in-out data-[side=bottom]:inset-x-0 data-[side=bottom]:bottom-0 data-[side=bottom]:h-auto data-[side=bottom]:border-t data-[side=left]:inset-y-0 data-[side=left]:left-0 data-[side=left]:h-full data-[side=left]:w-3/4 data-[side=left]:border-r data-[side=right]:inset-y-0 data-[side=right]:right-0 data-[side=right]:h-full data-[side=right]:w-3/4 data-[side=right]:border-l data-[side=top]:inset-x-0 data-[side=top]:top-0 data-[side=top]:h-auto data-[side=top]:border-b data-[side=left]:sm:max-w-sm data-[side=right]:sm:max-w-sm data-open:animate-in data-open:fade-in-0 data-[side=bottom]:data-open:slide-in-from-bottom-10 data-[side=left]:data-open:slide-in-from-left-10 data-[side=right]:data-open:slide-in-from-right-10 data-[side=top]:data-open:slide-in-from-top-10 data-closed:animate-out data-closed:fade-out-0 data-[side=bottom]:data-closed:slide-out-to-bottom-10 data-[side=left]:data-closed:slide-out-to-left-10 data-[side=right]:data-closed:slide-out-to-right-10 data-[side=top]:data-closed:slide-out-to-top-10',
          local.class,
        )}
        {...rest}
      >
        {local.children}
        <Show when={local.showCloseButton ?? true}>
          <KDialog.CloseButton data-slot="sheet-close" class={buttonVariants({ variant: 'ghost', size: 'icon-sm', class: 'absolute top-3 right-3' })}>
            <XIcon />
            <span class="sr-only">Close</span>
          </KDialog.CloseButton>
        </Show>
      </KDialog.Content>
    </KDialog.Portal>
  );
}
export const SheetHeader = slotted('sheet-header', 'gap-0.5 p-4 flex flex-col');
export function SheetTitle(props: { class?: string; children: JSX.Element }) {
  return <KDialog.Title data-slot="sheet-title" class={cn('text-foreground text-base font-medium', props.class)}>{props.children}</KDialog.Title>;
}
export function SheetDescription(props: { class?: string; children: JSX.Element }) {
  return <KDialog.Description data-slot="sheet-description" class={cn('text-muted-foreground text-sm', props.class)}>{props.children}</KDialog.Description>;
}
