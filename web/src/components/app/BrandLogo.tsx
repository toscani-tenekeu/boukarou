export function BrandLogo(props: { size?: number }) {
  return <img src="/favicon.svg" alt="" width={props.size ?? 32} height={props.size ?? 32} class="shrink-0" />;
}
