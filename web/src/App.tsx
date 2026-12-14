import { Navigate, useCurrentMatches, useLocation, useNavigate, type RouteDefinition, type RouteSectionProps } from '@solidjs/router';
import { createEffect, createMemo, lazy, onCleanup, Show, untrack } from 'solid-js';
import { Toaster } from '@/components/ui/sonner';
import { onAuthError } from '@/lib/api';
import { t } from '@/lib/i18n';
import { ready, refreshSession, setUser, user } from '@/lib/session';

/** The sign-in page, with where to come back to (slashes left readable, as before). */
const loginFor = (next: string) => `/login?next=${encodeURIComponent(next).replace(/%2F/g, '/')}`;

/** What a route needs: its title, whether it is open to visitors, whether it is for administrators. */
type RouteInfo = { title?: string; open?: boolean; admin?: boolean };

export const routes: RouteDefinition[] = [
  { path: '/login', component: lazy(() => import('@/pages/Login')), info: { open: true, title: 'Sign in' } },
  { path: '/password', component: lazy(() => import('@/pages/ForcePassword')), info: { title: 'Choose a password' } },
  {
    path: '/',
    component: lazy(() => import('@/components/AppLayout')),
    children: [
      { path: '/', component: lazy(() => import('@/pages/Containers')), info: { title: 'My containers' } },
      { path: '/new', component: lazy(() => import('@/pages/NewContainer')), info: { title: 'New container' } },
      { path: '/c/:id/:tab?', component: lazy(() => import('@/pages/Container')), info: { title: 'Container' } },
      { path: '/account', component: lazy(() => import('@/pages/Account')), info: { title: 'Account & security' } },
      { path: '/admin', component: lazy(() => import('@/pages/admin/Overview')), info: { admin: true, title: 'Overview' } },
      { path: '/admin/users', component: lazy(() => import('@/pages/admin/Users')), info: { admin: true, title: 'Users' } },
      { path: '/admin/users/:uid', component: lazy(() => import('@/pages/admin/UserDetail')), info: { admin: true, title: 'User' } },
      { path: '/admin/containers', component: lazy(() => import('@/pages/admin/Containers')), info: { admin: true, title: 'Containers' } },
      { path: '/admin/activity', component: lazy(() => import('@/pages/admin/Activity')), info: { admin: true, title: 'Activity' } },
      { path: '/admin/settings', component: lazy(() => import('@/pages/admin/Settings')), info: { admin: true, title: 'Settings' } },
    ],
  },
  { path: '*', component: () => <Navigate href="/" /> },
];

/**
 * The router's root: checks each navigation against the session (sign-in, forced password change,
 * administrator pages), keeps the tab title in step, and holds the toasts.
 */
export function App(props: RouteSectionProps) {
  const location = useLocation();
  const navigate = useNavigate();
  const matches = useCurrentMatches();
  const info = (): RouteInfo | undefined => matches().at(-1)?.route.info as RouteInfo | undefined;
  const fullPath = () => location.pathname + location.search + location.hash;

  if (!ready()) void refreshSession();

  /** true when the page may show, or where to send the visitor instead. Re-checked on each navigation only. */
  const verdict = createMemo((): true | string | null => {
    const path = location.pathname;
    const full = fullPath();
    const route = info();
    const matched = matches().length > 0;
    if (!ready()) return null;
    return untrack(() => {
      const u = user();
      if (!matched) return true; // The catch-all sends people home.
      if (route?.open) return u ? '/' : true;
      if (!u) return full === '/' ? '/login' : loginFor(full);
      if (u.mustChangePassword) return path === '/password' ? true : '/password';
      if (path === '/password') return '/';
      if (route?.admin && u.role !== 'admin') return '/';
      return true;
    });
  });

  createEffect(() => {
    const v = verdict();
    if (typeof v === 'string') navigate(v, { replace: true });
  });

  createEffect(() => {
    const title = info()?.title;
    const text = title ? t(title) : '';
    document.title = text ? `${text} · Boukarou` : 'Boukarou';
  });

  // An expired session, or a password the administrator just reset, sends people back to the right page.
  const stop = onAuthError(async (error) => {
    if (error.status === 401) {
      setUser(null);
      if (!info()?.open) navigate(loginFor(fullPath()));
    } else if (error.code === 'must_change_password') {
      await refreshSession();
      navigate('/password');
    }
  });
  onCleanup(stop);

  return (
    <>
      <Show when={verdict() === true}>{props.children}</Show>
      <Toaster />
    </>
  );
}
