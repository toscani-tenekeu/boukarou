import { A, useCurrentMatches, useLocation, useNavigate, type RouteSectionProps } from '@solidjs/router';
import {
  ActivityIcon, BoxesIcon, ContainerIcon, GaugeIcon, LanguagesIcon, LogOutIcon, MoonIcon, PlusIcon, SettingsIcon,
  ShieldCheckIcon, SunIcon, UserCogIcon, UsersIcon,
} from 'lucide-solid';
import { createMemo, For, Show, type Component, type JSX } from 'solid-js';
import { Dynamic } from 'solid-js/web';
import { BrandLogo } from '@/components/app/BrandLogo';
import { Button, buttonVariants } from '@/components/ui/button';
import {
  DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuLabel, DropdownMenuSeparator, DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { Separator } from '@/components/ui/misc';
import {
  Sidebar, SidebarContent, SidebarFooter, SidebarGroup, SidebarGroupContent, SidebarGroupLabel, SidebarHeader,
  SidebarInset, SidebarMenu, SidebarMenuButton, SidebarMenuItem, SidebarProvider, SidebarRail, SidebarTrigger,
} from '@/components/ui/sidebar';
import { post } from '@/lib/api';
import { lang, setLang, t } from '@/lib/i18n';
import { setUser, user, version } from '@/lib/session';
import { mode, setTheme } from '@/lib/theme';

type NavLink = { to: string; label: string; icon: Component<{ class?: string }>; active: boolean };

function NavGroup(props: { label: string; links: NavLink[] }) {
  return (
    <SidebarGroup>
      <SidebarGroupLabel>{props.label}</SidebarGroupLabel>
      <SidebarGroupContent>
        <SidebarMenu>
          <For each={props.links}>
            {(link) => (
              <SidebarMenuItem>
                <SidebarMenuButton as={A} href={link.to} isActive={link.active} tooltip={link.label}>
                  <Dynamic component={link.icon} />
                  <span>{link.label}</span>
                </SidebarMenuButton>
              </SidebarMenuItem>
            )}
          </For>
        </SidebarMenu>
      </SidebarGroupContent>
    </SidebarGroup>
  );
}

export default function AppLayout(props: RouteSectionProps): JSX.Element {
  const location = useLocation();
  const navigate = useNavigate();
  const matches = useCurrentMatches();
  const path = () => location.pathname;

  const isAdmin = () => user()?.role === 'admin';

  const app = createMemo<NavLink[]>(() => [
    { to: '/', label: t('My containers'), icon: ContainerIcon, active: path() === '/' || path().startsWith('/c/') },
    { to: '/new', label: t('New container'), icon: PlusIcon, active: path() === '/new' },
  ]);
  const adminLinks = createMemo<NavLink[]>(() => [
    { to: '/admin', label: t('Overview'), icon: GaugeIcon, active: path() === '/admin' },
    { to: '/admin/users', label: t('Users'), icon: UsersIcon, active: path().startsWith('/admin/users') },
    { to: '/admin/containers', label: t('Containers'), icon: BoxesIcon, active: path() === '/admin/containers' },
    { to: '/admin/activity', label: t('Activity'), icon: ActivityIcon, active: path() === '/admin/activity' },
    { to: '/admin/settings', label: t('Settings'), icon: SettingsIcon, active: path() === '/admin/settings' },
  ]);

  const title = () => {
    const info = matches().at(-1)?.route.info;
    return typeof info?.title === 'string' ? t(info.title) : '';
  };

  async function signOut() {
    await post('/api/auth/logout').catch(() => null);
    setUser(null);
    navigate('/login');
  }

  return (
    <SidebarProvider>
      <Sidebar collapsible="icon">
        <SidebarHeader>
          <SidebarMenu>
            <SidebarMenuItem>
              <SidebarMenuButton as={A} href="/" size="lg">
                <BrandLogo size={32} />
                <div class="grid flex-1 text-left leading-tight">
                  <span class="truncate font-semibold">Boukarou</span>
                  <span class="text-muted-foreground truncate text-xs">{t('Container panel')}</span>
                </div>
              </SidebarMenuButton>
            </SidebarMenuItem>
          </SidebarMenu>
        </SidebarHeader>

        <SidebarContent>
          <NavGroup label={t('Containers')} links={app()} />
          <Show when={isAdmin()}>
            <NavGroup label={t('Admin console')} links={adminLinks()} />
          </Show>
        </SidebarContent>

        <SidebarFooter>
          <SidebarMenu>
            <SidebarMenuItem>
              <DropdownMenu placement="top-start">
                <DropdownMenuTrigger
                  as={(p: Record<string, unknown>) => (
                    <SidebarMenuButton {...p} size="lg" tooltip={user()?.username}>
                      <div class="bg-muted flex size-8 items-center justify-center rounded-lg font-mono text-sm font-semibold uppercase">
                        {user()?.username.slice(0, 2)}
                      </div>
                      <div class="grid flex-1 text-left leading-tight">
                        <span class="truncate font-mono text-sm font-medium">{user()?.username}</span>
                        <span class="text-muted-foreground truncate text-xs">{isAdmin() ? t('Administrator') : t('User')}</span>
                      </div>
                    </SidebarMenuButton>
                  )}
                />
                <DropdownMenuContent class="w-56">
                  <DropdownMenuLabel class="text-muted-foreground text-xs font-normal">Boukarou {version()}</DropdownMenuLabel>
                  <DropdownMenuItem onSelect={() => navigate('/account')}>
                    <ShieldCheckIcon /> {t('Account & security')}
                  </DropdownMenuItem>
                  <DropdownMenuItem onSelect={() => setLang(lang() === 'fr' ? 'en' : 'fr')}>
                    <LanguagesIcon /> {lang() === 'fr' ? 'English' : 'Français'}
                  </DropdownMenuItem>
                  <DropdownMenuSeparator />
                  <DropdownMenuItem onSelect={signOut}>
                    <LogOutIcon /> {t('Sign out')}
                  </DropdownMenuItem>
                </DropdownMenuContent>
              </DropdownMenu>
            </SidebarMenuItem>
          </SidebarMenu>
        </SidebarFooter>
        <SidebarRail />
      </Sidebar>

      <SidebarInset>
        <header class="bg-background/95 sticky top-0 z-20 flex h-14 shrink-0 items-center gap-2 border-b px-4 backdrop-blur">
          <SidebarTrigger class="-ml-1" />
          <Separator orientation="vertical" class="mr-2 h-4! self-center!" />
          <h1 class="min-w-0 truncate text-sm font-medium">{title()}</h1>
          <div class="ml-auto flex items-center gap-1">
            <Show when={isAdmin() && !path().startsWith('/admin')}>
              <A href="/admin" class={buttonVariants({ variant: 'ghost', size: 'sm' })}>
                <UserCogIcon data-icon="inline-start" /> {t('Admin console')}
              </A>
            </Show>
            <Button
              variant="ghost"
              size="icon"
              aria-label={mode() === 'dark' ? t('Light') : t('Dark')}
              onClick={() => setTheme(mode() === 'dark' ? 'light' : 'dark')}
            >
              <Show when={mode() === 'dark'} fallback={<MoonIcon />}>
                <SunIcon />
              </Show>
            </Button>
          </div>
        </header>
        <div class="mx-auto flex w-full max-w-6xl min-w-0 flex-1 flex-col gap-5 p-4 md:p-6">{props.children}</div>
      </SidebarInset>
    </SidebarProvider>
  );
}
