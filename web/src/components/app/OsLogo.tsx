import {
  siAlmalinux, siAlpinelinux, siArchlinux, siCentos, siDebian, siDevuan, siFedora,
  siGentoo, siLinux, siLinuxmint, siOpensuse, siRockylinux, siUbuntu,
} from 'simple-icons';
import { cn } from '@/lib/utils';

// Official distribution logos (simple-icons, CC0). Systems without a published mark show Tux.
const LOGOS: Record<string, { path: string; hex: string }> = {
  ubuntu: siUbuntu, debian: siDebian, alpine: siAlpinelinux, rocky: siRockylinux, alma: siAlmalinux,
  centos: siCentos, fedora: siFedora, arch: siArchlinux, gentoo: siGentoo, opensuse: siOpensuse,
  mint: siLinuxmint, devuan: siDevuan,
};

export function OsLogo(props: { family: string; size?: 'sm' | 'lg' }) {
  const logo = () => LOGOS[props.family] ?? siLinux;
  const color = () => (props.family in LOGOS ? `#${logo().hex}` : 'currentColor');
  return (
    <span class={cn('bg-muted/70 inline-flex shrink-0 items-center justify-center rounded-lg border', props.size === 'lg' ? 'size-12' : 'size-9')}>
      <svg viewBox="0 0 24 24" class={props.size === 'lg' ? 'size-7' : 'size-5'} aria-hidden="true">
        <path d={logo().path} fill={color()} />
      </svg>
    </span>
  );
}
