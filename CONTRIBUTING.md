# Contributing to Boukarou

Thanks for helping. Small, focused pull requests are the easiest to review.

## Before you start

- Open an issue first for anything bigger than a bug fix, so we can agree on the approach.
- One change per pull request. Link the issue with `Closes #N`.

## Development

```sh
bun install && (cd web && bun install)
bun run dev          # API on :1974, using ./data and the local LXD
bun run dev:web      # Vite dev server
bun run check        # type checks
bun run i18n         # untranslated French strings
```

Before opening a pull request, make sure `bun run check && bun run build` passes.

## Rules for changes

- Never expose host access to users: every container action goes through the `boukarou` LXD project and bridge.
- Keep English and French in step (`bun run i18n`).
- Use shadcn-vue components (add them with the CLI; don't hand-edit generated ones).
- Keep user-facing text short and plain.

## Pull requests

- Describe what changed and how you tested it.
- Screenshots help for interface changes.
