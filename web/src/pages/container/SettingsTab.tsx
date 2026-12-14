import { useNavigate } from '@solidjs/router';
import { KeyRoundIcon, RotateCwIcon, Trash2Icon } from 'lucide-solid';
import { createMemo, createSignal, Show } from 'solid-js';
import { ConfirmDialog } from '@/components/app/ConfirmDialog';
import { Button } from '@/components/ui/button';
import { Card, CardAction, CardContent, CardDescription, CardHeader, CardTitle } from '@/components/ui/card';
import { Field, FieldDescription, FieldLabel } from '@/components/ui/field';
import { Input } from '@/components/ui/input';
import { Spinner } from '@/components/ui/misc';
import { Select } from '@/components/ui/select';
import { toast } from '@/components/ui/sonner';
import { del, messageOf, post } from '@/lib/api';
import { t } from '@/lib/i18n';
import { createApiResource } from '@/lib/resource';
import type { Detail, Image } from '@/lib/types';

export function SettingsTab(props: { d: Detail; onChanged: () => void; onPassword: (password: string) => void }) {
  const navigate = useNavigate();
  const inst = () => props.d.instance;
  const images = createApiResource<{ images: Image[] }>('/api/images');
  const imageList = createMemo(() => {
    const list = images.data()?.images ?? [];
    return list.some((i) => i.id === inst().image.id) ? list : [inst().image, ...list];
  });

  const [pwBusy, setPwBusy] = createSignal(false);
  const [imageId, setImageId] = createSignal(inst().image.id);
  const [sshKey, setSshKey] = createSignal('');
  const [reinstallOpen, setReinstallOpen] = createSignal(false);
  const [deleteOpen, setDeleteOpen] = createSignal(false);
  const running = () => inst().status === 'running';

  async function newPassword() {
    setPwBusy(true);
    try {
      const r = await post<{ password: string }>(`/api/instances/${inst().id}/root-password`);
      props.onPassword(r.password);
    } catch (failure) {
      toast.error(messageOf(failure));
    }
    setPwBusy(false);
  }

  return (
    <>
      <Card>
        <CardHeader>
          <CardTitle class="flex items-center gap-2">
            <KeyRoundIcon class="size-4" /> {t('Root password')}
          </CardTitle>
          <CardDescription>{t('Generate a new root password. The old one stops working right away.')}</CardDescription>
          <CardAction>
            <Button variant="outline" disabled={!running() || pwBusy()} onClick={newPassword}>
              <Show when={pwBusy()} fallback={<KeyRoundIcon data-icon="inline-start" />}>
                <Spinner data-icon="inline-start" />
              </Show>{' '}
              {t('New password')}
            </Button>
          </CardAction>
        </CardHeader>
        <Show when={!running()}>
          <CardContent>
            <p class="text-muted-foreground text-sm">{t('Start the container first.')}</p>
          </CardContent>
        </Show>
      </Card>

      <Card class="border-destructive/30">
        <CardHeader>
          <CardTitle class="flex items-center gap-2">
            <RotateCwIcon class="size-4" /> {t('Reinstall')}
          </CardTitle>
          <CardDescription>{t('Wipe the disk and start again from a fresh system. Name, IP address, SSH port and domains are kept.')}</CardDescription>
        </CardHeader>
        <CardContent class="flex flex-col gap-4">
          <div class="grid gap-4 sm:grid-cols-2">
            <Field>
              <FieldLabel>{t('Operating system')}</FieldLabel>
              <Select
                class="w-full"
                aria-label={t('Operating system')}
                value={imageId()}
                onChange={setImageId}
                options={imageList().map((i) => ({ value: i.id, label: `${i.name} ${i.version}` }))}
              />
            </Field>
            <Field>
              <FieldLabel for="ri-key">{t('SSH public key (optional)')}</FieldLabel>
              <Input id="ri-key" value={sshKey()} onValue={setSshKey} class="font-mono" placeholder="ssh-ed25519 AAAA…" spellcheck={false} />
              <Show when={inst().hasSshKey}>
                <FieldDescription>{t('Leave empty to keep the current key.')}</FieldDescription>
              </Show>
            </Field>
          </div>
          <div>
            <Button variant="destructive" disabled={!!inst().busy || inst().status === 'reinstalling'} onClick={() => setReinstallOpen(true)}>
              <RotateCwIcon data-icon="inline-start" /> {t('Reinstall…')}
            </Button>
          </div>
        </CardContent>
      </Card>

      <Card class="border-destructive/30">
        <CardHeader>
          <CardTitle class="flex items-center gap-2">
            <Trash2Icon class="size-4" /> {t('Delete container')}
          </CardTitle>
          <CardDescription>{t('Removes the container, its snapshots and its domains. This cannot be undone.')}</CardDescription>
          <CardAction>
            <Button variant="destructive" disabled={!!inst().busy} onClick={() => setDeleteOpen(true)}>
              <Trash2Icon data-icon="inline-start" /> {t('Delete…')}
            </Button>
          </CardAction>
        </CardHeader>
      </Card>

      <ConfirmDialog
        open={reinstallOpen()}
        onOpenChange={setReinstallOpen}
        title={t('Reinstall {n}?', { n: inst().name })}
        description={t('All files on the container are erased. Take a snapshot first if you may need them.')}
        word={inst().name}
        action={t('Reinstall')}
        destructive
        confirm={async () => {
          await post(`/api/instances/${inst().id}/reinstall`, { imageId: imageId(), sshKey: sshKey().trim() || undefined, confirm: inst().name });
          setSshKey('');
          props.onChanged();
          navigate(`/c/${inst().id}`, { replace: true });
        }}
      />
      <ConfirmDialog
        open={deleteOpen()}
        onOpenChange={setDeleteOpen}
        title={t('Delete {n}?', { n: inst().name })}
        description={t('The container, its snapshots and its domains are removed for good.')}
        word={inst().name}
        action={t('Delete container')}
        destructive
        confirm={async () => {
          const name = inst().name;
          await del(`/api/instances/${inst().id}`, { confirm: name });
          toast.success(t('{n} deleted', { n: name }));
          navigate('/');
        }}
      />
    </>
  );
}
