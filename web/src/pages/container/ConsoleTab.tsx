import { FitAddon } from '@xterm/addon-fit';
import { Terminal } from '@xterm/xterm';
import { RotateCwIcon } from 'lucide-solid';
import { createEffect, createSignal, on, onCleanup, Show } from 'solid-js';
import { Button } from '@/components/ui/button';
import { Card, CardContent } from '@/components/ui/card';
import { t } from '@/lib/i18n';
import type { Instance } from '@/lib/types';

/** A root shell in the browser, over a websocket to the container. */
export function ConsoleTab(props: { inst: Instance }) {
  const [state, setState] = createSignal<'connecting' | 'open' | 'closed'>('connecting');
  const [attempt, setAttempt] = createSignal(0);
  const running = () => props.inst.status === 'running';
  let box: HTMLDivElement | undefined;
  let cleanup: (() => void) | null = null;

  function connect() {
    cleanup?.();
    cleanup = null;
    if (!running() || !box) return;
    const term = new Terminal({
      fontFamily: '"JetBrains Mono Variable", ui-monospace, monospace',
      fontSize: 13.5,
      cursorBlink: true,
      scrollback: 5000,
      theme: { background: '#121110', foreground: '#e9e6df', cursor: '#e07a52', selectionBackground: '#5a3a2c' },
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(box);
    fit.fit();
    setState('connecting');
    const proto = location.protocol === 'https:' ? 'wss' : 'ws';
    const ws = new WebSocket(`${proto}://${location.host}/api/instances/${props.inst.id}/terminal?cols=${term.cols}&rows=${term.rows}`);
    ws.binaryType = 'arraybuffer';
    const decoder = new TextDecoder();
    ws.onopen = () => {
      setState('open');
      term.focus();
    };
    ws.onmessage = (e) => term.write(typeof e.data === 'string' ? e.data : decoder.decode(new Uint8Array(e.data), { stream: true }));
    ws.onclose = () => {
      setState('closed');
      term.write(`\r\n\x1b[2m${t('Session closed.')}\x1b[0m\r\n`);
    };
    const input = term.onData((d) => ws.readyState === WebSocket.OPEN && ws.send(JSON.stringify({ t: 'i', d })));
    const resize = term.onResize(({ cols, rows }) => ws.readyState === WebSocket.OPEN && ws.send(JSON.stringify({ t: 'r', c: cols, r: rows })));
    const observer = new ResizeObserver(() => {
      try {
        fit.fit();
      } catch {
        // Hidden or detached: nothing to fit.
      }
    });
    observer.observe(box);
    cleanup = () => {
      observer.disconnect();
      input.dispose();
      resize.dispose();
      ws.onclose = null;
      ws.close();
      term.dispose();
    };
  }

  // Effects run after the box is in the page, so the terminal can measure it.
  createEffect(on([() => props.inst.id, running, attempt], connect));
  onCleanup(() => cleanup?.());

  return (
    <Show
      when={running()}
      fallback={
        <Card>
          <CardContent class="text-muted-foreground text-sm">{t('Start the container to open a console.')}</CardContent>
        </Card>
      }
    >
      <div class="flex flex-col gap-2">
        <div class="flex min-h-8 items-center justify-between gap-2">
          <span class="text-muted-foreground flex items-center gap-2 text-sm">
            <span
              class="size-2 rounded-full"
              classList={{
                'bg-emerald-500': state() === 'open',
                'animate-pulse bg-amber-500': state() === 'connecting',
                'bg-muted-foreground/50': state() === 'closed',
              }}
            />
            {state() === 'open' ? t('Connected as root.') : state() === 'connecting' ? t('Connecting…') : t('Disconnected.')}
          </span>
          <Show when={state() === 'closed'}>
            <Button size="sm" variant="outline" onClick={() => setAttempt(attempt() + 1)}>
              <RotateCwIcon data-icon="inline-start" /> {t('Reconnect')}
            </Button>
          </Show>
        </div>
        <div class="overflow-hidden rounded-xl border bg-[#121110] p-2">
          <div ref={box} class="h-[min(70vh,560px)] w-full" />
        </div>
      </div>
    </Show>
  );
}
