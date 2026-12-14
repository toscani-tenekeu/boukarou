import type { JSX } from 'solid-js';
import { BrandLogo } from '@/components/app/BrandLogo';
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card';

export function AuthCard(props: { title: string; description: string; children: JSX.Element }) {
  return (
    <div class="bg-muted flex min-h-svh flex-col items-center justify-center gap-6 p-6">
      <div class="flex items-center gap-2 text-lg font-semibold tracking-tight">
        <BrandLogo size={36} />
        Boukarou
      </div>
      <Card class="w-full max-w-sm">
        <CardHeader>
          <CardTitle>{props.title}</CardTitle>
          <CardDescription>{props.description}</CardDescription>
        </CardHeader>
        <CardContent>{props.children}</CardContent>
      </Card>
    </div>
  );
}
