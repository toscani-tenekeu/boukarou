import { Area, Axis, Crosshair, CurveType, Line, Tooltip, XYContainer } from '@unovis/ts';
import { createEffect, onCleanup, onMount } from 'solid-js';
import { lang } from '@/lib/i18n';

type Series<T> = { key: keyof T & string; label: string; color: string };

const escape = (text: string) => text.replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]!);

/** An area chart over time, drawn with Unovis, with a tooltip that follows the cursor. */
export function MetricChart<T extends { at: number }>(props: {
  data: T[];
  series: Series<T>[];
  rangeMs: number;
  max?: number;
  format: (value: number) => string;
}) {
  let element!: HTMLDivElement;
  let chart: XYContainer<T> | undefined;

  const locale = () => (lang() === 'fr' ? 'fr-FR' : 'en-GB');
  const full = (value: number | Date) =>
    new Date(value).toLocaleString(locale(), { day: '2-digit', month: 'short', hour: '2-digit', minute: '2-digit' });

  /** The tooltip: the time, then each series with its value in the chart's own unit. */
  const tooltip = (d: T) => {
    const rows = props.series
      .map(
        (s) => `<div style="display:flex;align-items:center;gap:8px;justify-content:space-between">
        <span style="display:flex;align-items:center;gap:6px;color:var(--muted-foreground)"><i style="width:8px;height:8px;border-radius:2px;background:${s.color}"></i>${escape(s.label)}</span>
        <span style="font-family:var(--font-mono,monospace);font-weight:500">${escape(props.format(Number(d[s.key])))}</span>
      </div>`,
      )
      .join('');
    return `<div style="display:grid;gap:6px;min-width:140px;padding:6px 10px;border:1px solid var(--border);border-radius:8px;background:var(--background);font-size:12px;box-shadow:0 8px 24px rgba(0,0,0,.12)">
    <div style="font-weight:500">${escape(full(d.at))}</div>${rows}</div>`;
  };

  function config() {
    const rangeMs = props.rangeMs;
    const loc = locale();
    const format = props.format;
    const accessors = props.series.map((s) => (d: T) => Number(d[s.key]));
    const colors = props.series.map((s) => s.color);
    const x = (d: T) => d.at;
    return {
      yDomain: props.max ? ([0, props.max] as [number, number]) : undefined,
      margin: { left: 4, right: 8, top: 6 },
      components: [
        new Area<T>({ x, y: accessors, color: colors, opacity: 0.12, curveType: CurveType.MonotoneX }),
        new Line<T>({ x, y: accessors, color: colors, lineWidth: 1.5, curveType: CurveType.MonotoneX }),
      ],
      xAxis: new Axis<T>({
        type: 'x',
        numTicks: 5,
        tickLine: false,
        domainLine: false,
        gridLine: false,
        tickFormat: (value: number | Date) =>
          new Date(value).toLocaleString(loc, rangeMs > 24 * 3600e3 ? { weekday: 'short', hour: '2-digit' } : { hour: '2-digit', minute: '2-digit' }),
      }),
      yAxis: new Axis<T>({
        type: 'y',
        numTicks: 3,
        tickLine: false,
        domainLine: false,
        tickFormat: (value: number | Date) => format(Number(value)),
      }),
      tooltip: new Tooltip({}),
      crosshair: new Crosshair<T>({ template: tooltip, color: colors }),
    };
  }

  onMount(() => {
    createEffect(() => {
      const next = config();
      const data = props.data;
      if (!chart) chart = new XYContainer<T>(element, next, data);
      else chart.update(next, undefined, data);
    });
  });
  onCleanup(() => chart?.destroy());

  return (
    <div
      data-slot="chart"
      class="flex aspect-auto h-44 w-full flex-col justify-center text-xs [&_[data-vis-xy-container]]:h-full [&_[data-vis-xy-container]]:w-full"
      style={{
        '--vis-tooltip-padding': '0px',
        '--vis-tooltip-background-color': 'transparent',
        '--vis-tooltip-border-color': 'transparent',
        '--vis-tooltip-text-color': 'none',
        '--vis-tooltip-shadow-color': 'none',
        '--vis-tooltip-backdrop-filter': 'none',
        '--vis-crosshair-circle-stroke-color': '#0000',
        '--vis-crosshair-line-stroke-width': '1px',
        '--vis-font-family': 'var(--font-sans)',
      }}
    >
      <div ref={element} class="h-full w-full" />
    </div>
  );
}
