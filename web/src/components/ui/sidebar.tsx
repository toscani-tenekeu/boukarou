// The collapsible app sidebar: icons only when collapsed on desktop, a sheet on phones.
import { PanelLeftIcon } from 'lucide-solid';
import {
  createContext, createMemo, createSignal, onCleanup, Show, splitProps, useContext, type JSX, type ValidComponent,
} from 'solid-js';
import { Dynamic } from 'solid-js/web';
import { cn } from '@/lib/utils';
import { Button } from './button';
import { slotted } from './card';
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from './dialog';
import { TooltipContent, TooltipRoot, TooltipTrigger } from './tooltip';

const COOKIE = 'sidebar_state';
const COOKIE_MAX_AGE = 60 * 60 * 24 * 7;
const WIDTH = '16rem';
const WIDTH_MOBILE = '18rem';
const WIDTH_ICON = '3rem';
const SHORTCUT = 'b';
const MOBILE_BREAKPOINT = 768;

type SidebarState = {
  state: () => 'expanded' | 'collapsed';
  open: () => boolean;
  setOpen: (value: boolean) => void;
  isMobile: () => boolean;
  openMobile: () => boolean;
  setOpenMobile: (value: boolean) => void;
  toggleSidebar: () => void;
};

const SidebarContext = createContext<SidebarState>();

export function useSidebar() {
  const context = useContext(SidebarContext);
  if (!context) throw new Error('useSidebar must be used inside SidebarProvider');
  return context;
}

export function SidebarProvider(props: { class?: string; children: JSX.Element }) {
  const query = matchMedia(`(max-width: ${MOBILE_BREAKPOINT - 1}px)`);
  const [isMobile, setIsMobile] = createSignal(query.matches);
  const onMedia = (e: MediaQueryListEvent) => setIsMobile(e.matches);
  query.addEventListener('change', onMedia);

  const [open, setOpenSignal] = createSignal(!document.cookie.includes(`${COOKIE}=false`));
  const [openMobile, setOpenMobile] = createSignal(false);
  const setOpen = (value: boolean) => {
    setOpenSignal(value);
    // Keeps the choice across visits.
    document.cookie = `${COOKIE}=${value}; path=/; max-age=${COOKIE_MAX_AGE}`;
  };
  const toggleSidebar = () => (isMobile() ? setOpenMobile(!openMobile()) : setOpen(!open()));
  const onKey = (event: KeyboardEvent) => {
    if (event.key === SHORTCUT && (event.metaKey || event.ctrlKey)) {
      event.preventDefault();
      toggleSidebar();
    }
  };
  addEventListener('keydown', onKey);
  onCleanup(() => {
    query.removeEventListener('change', onMedia);
    removeEventListener('keydown', onKey);
  });
  const state = createMemo(() => (open() ? 'expanded' : 'collapsed'));

  return (
    <SidebarContext.Provider value={{ state, open, setOpen, isMobile, openMobile, setOpenMobile, toggleSidebar }}>
      <div
        data-slot="sidebar-wrapper"
        style={{ '--sidebar-width': WIDTH, '--sidebar-width-icon': WIDTH_ICON }}
        class={cn('group/sidebar-wrapper has-data-[variant=inset]:bg-sidebar flex min-h-svh w-full', props.class)}
      >
        {props.children}
      </div>
    </SidebarContext.Provider>
  );
}

export function Sidebar(props: { collapsible?: 'offcanvas' | 'icon' | 'none'; side?: 'left' | 'right'; class?: string; children: JSX.Element }) {
  const sidebar = useSidebar();
  const side = () => props.side ?? 'left';
  const collapsible = () => props.collapsible ?? 'offcanvas';
  return (
    <Show
      when={!sidebar.isMobile()}
      fallback={
        <Sheet open={sidebar.openMobile()} onOpenChange={sidebar.setOpenMobile}>
          <SheetContent
            data-sidebar="sidebar"
            data-slot="sidebar"
            data-mobile="true"
            side={side()}
            showCloseButton={false}
            class="bg-sidebar text-sidebar-foreground w-(--sidebar-width) p-0"
            style={{ '--sidebar-width': WIDTH_MOBILE }}
          >
            <SheetHeader class="sr-only">
              <SheetTitle>Sidebar</SheetTitle>
              <SheetDescription>Displays the mobile sidebar.</SheetDescription>
            </SheetHeader>
            <div class="flex h-full w-full flex-col">{props.children}</div>
          </SheetContent>
        </Sheet>
      }
    >
      <div
        class="group peer text-sidebar-foreground hidden md:block"
        data-slot="sidebar"
        data-state={sidebar.state()}
        data-collapsible={sidebar.state() === 'collapsed' ? collapsible() : ''}
        data-variant="sidebar"
        data-side={side()}
      >
        <div
          data-slot="sidebar-gap"
          class={cn(
            'transition-[width] duration-200 ease-linear relative w-(--sidebar-width) bg-transparent',
            'group-data-[collapsible=offcanvas]:w-0',
            'group-data-[side=right]:rotate-180',
            'group-data-[collapsible=icon]:w-(--sidebar-width-icon)',
          )}
        />
        <div
          data-slot="sidebar-container"
          data-side={side()}
          class={cn(
            'fixed inset-y-0 z-10 hidden h-svh w-(--sidebar-width) transition-[left,right,width] duration-200 ease-linear md:flex',
            side() === 'left'
              ? 'left-0 group-data-[collapsible=offcanvas]:left-[calc(var(--sidebar-width)*-1)]'
              : 'right-0 group-data-[collapsible=offcanvas]:right-[calc(var(--sidebar-width)*-1)]',
            'group-data-[collapsible=icon]:w-(--sidebar-width-icon) group-data-[side=left]:border-r group-data-[side=right]:border-l',
            props.class,
          )}
        >
          <div data-sidebar="sidebar" data-slot="sidebar-inner" class="bg-sidebar flex size-full flex-col">
            {props.children}
          </div>
        </div>
      </div>
    </Show>
  );
}

export const SidebarHeader = slotted('sidebar-header', 'gap-2 p-2 flex flex-col');
export const SidebarFooter = slotted('sidebar-footer', 'gap-2 p-2 flex flex-col');
export const SidebarContent = slotted(
  'sidebar-content',
  'no-scrollbar gap-0 flex min-h-0 flex-1 flex-col overflow-auto group-data-[collapsible=icon]:overflow-hidden',
);
export const SidebarGroup = slotted('sidebar-group', 'p-2 relative flex w-full min-w-0 flex-col');
export const SidebarGroupLabel = slotted(
  'sidebar-group-label',
  'text-sidebar-foreground/70 ring-sidebar-ring h-8 rounded-md px-2 text-xs font-medium transition-[margin,opacity] duration-200 ease-linear group-data-[collapsible=icon]:pointer-events-none group-data-[collapsible=icon]:-mt-8 group-data-[collapsible=icon]:select-none group-data-[collapsible=icon]:opacity-0 focus-visible:ring-2 [&>svg]:size-4 flex shrink-0 items-center outline-hidden [&>svg]:shrink-0',
);
export const SidebarGroupContent = slotted('sidebar-group-content', 'text-sm w-full');

export function SidebarMenu(props: { class?: string; children: JSX.Element }) {
  return <ul data-slot="sidebar-menu" data-sidebar="menu" class={cn('gap-0 flex w-full min-w-0 flex-col', props.class)}>{props.children}</ul>;
}
export function SidebarMenuItem(props: { class?: string; children: JSX.Element }) {
  return <li data-slot="sidebar-menu-item" data-sidebar="menu-item" class={cn('group/menu-item relative', props.class)}>{props.children}</li>;
}

const MENU_BUTTON =
  'ring-sidebar-ring hover:bg-sidebar-accent hover:text-sidebar-accent-foreground active:bg-sidebar-accent active:text-sidebar-accent-foreground data-active:bg-sidebar-accent data-active:text-sidebar-accent-foreground data-open:hover:bg-sidebar-accent data-open:hover:text-sidebar-accent-foreground gap-2 rounded-md p-2 text-left text-sm transition-[width,height,padding] group-has-data-[sidebar=menu-action]/menu-item:pr-8 group-data-[collapsible=icon]:size-8! group-data-[collapsible=icon]:p-2! focus-visible:ring-2 data-active:font-medium peer/menu-button group/menu-button flex w-full items-center overflow-hidden outline-hidden disabled:pointer-events-none disabled:opacity-50 aria-disabled:pointer-events-none aria-disabled:opacity-50 [&_svg]:size-4 [&_svg]:shrink-0 [&>span:last-child]:truncate';
const MENU_BUTTON_SIZES = {
  default: 'h-8 text-sm',
  sm: 'h-7 text-xs',
  lg: 'h-12 text-sm group-data-[collapsible=icon]:p-0!',
};

type MenuButtonOwn = {
  /** The element or component to render, e.g. a router link (`as={A}` with `href`). A button by default. */
  as?: ValidComponent;
  size?: keyof typeof MENU_BUTTON_SIZES;
  isActive?: boolean;
  /** Shown beside the icon when the sidebar is collapsed. */
  tooltip?: string;
  class?: string;
  children?: JSX.Element;
};
/** Any other prop (href, onClick…) goes to the rendered element. */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
type MenuButtonProps = MenuButtonOwn & Record<string, any>;

function MenuButtonChild(props: MenuButtonProps) {
  const [local, rest] = splitProps(props, ['as', 'size', 'isActive', 'class', 'children']);
  return (
    <Dynamic
      component={local.as ?? 'button'}
      data-slot="sidebar-menu-button"
      data-sidebar="menu-button"
      data-size={local.size ?? 'default'}
      data-active={local.isActive || undefined}
      class={cn(MENU_BUTTON, 'hover:bg-sidebar-accent hover:text-sidebar-accent-foreground', MENU_BUTTON_SIZES[local.size ?? 'default'], local.class)}
      {...rest}
    >
      {local.children}
    </Dynamic>
  );
}

export function SidebarMenuButton(props: MenuButtonProps) {
  const sidebar = useSidebar();
  const [local, rest] = splitProps(props, ['tooltip', 'as']);
  return (
    <Show when={local.tooltip} fallback={<MenuButtonChild as={local.as} {...rest} />}>
      <TooltipRoot placement="right" openDelay={0} closeDelay={0} disabled={sidebar.state() !== 'collapsed' || sidebar.isMobile()}>
        <TooltipTrigger as={(p: Record<string, unknown>) => <MenuButtonChild {...p} as={local.as} />} {...rest} />
        <TooltipContent>{local.tooltip}</TooltipContent>
      </TooltipRoot>
    </Show>
  );
}

export function SidebarRail() {
  const sidebar = useSidebar();
  return (
    <button
      data-sidebar="rail"
      data-slot="sidebar-rail"
      aria-label="Toggle Sidebar"
      tabIndex={-1}
      title="Toggle Sidebar"
      class={cn(
        'hover:after:bg-sidebar-border absolute inset-y-0 z-20 hidden w-4 transition-all ease-linear group-data-[side=left]:-right-4 group-data-[side=right]:left-0 after:absolute after:inset-y-0 after:start-1/2 after:w-0.5 sm:flex ltr:-translate-x-1/2 rtl:-translate-x-1/2',
        'in-data-[side=left]:cursor-w-resize in-data-[side=right]:cursor-e-resize',
        '[[data-side=left][data-state=collapsed]_&]:cursor-e-resize [[data-side=right][data-state=collapsed]_&]:cursor-w-resize',
        'group-data-[collapsible=offcanvas]:translate-x-0 group-data-[collapsible=offcanvas]:after:left-full hover:group-data-[collapsible=offcanvas]:bg-sidebar',
        '[[data-side=left][data-collapsible=offcanvas]_&]:-right-2',
        '[[data-side=right][data-collapsible=offcanvas]_&]:-left-2',
      )}
      onClick={() => sidebar.toggleSidebar()}
    />
  );
}

export function SidebarInset(props: { class?: string; children: JSX.Element }) {
  return (
    <main
      data-slot="sidebar-inset"
      class={cn(
        'bg-background md:peer-data-[variant=inset]:m-2 md:peer-data-[variant=inset]:ml-0 md:peer-data-[variant=inset]:rounded-xl md:peer-data-[variant=inset]:shadow-sm md:peer-data-[variant=inset]:peer-data-[state=collapsed]:ml-2 relative flex w-full flex-1 flex-col',
        props.class,
      )}
    >
      {props.children}
    </main>
  );
}

export function SidebarTrigger(props: { class?: string }) {
  const sidebar = useSidebar();
  return (
    <Button data-sidebar="trigger" data-slot="sidebar-trigger" variant="ghost" size="icon-sm" class={props.class} onClick={() => sidebar.toggleSidebar()}>
      <PanelLeftIcon />
      <span class="sr-only">Toggle Sidebar</span>
    </Button>
  );
}
