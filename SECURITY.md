# Security

## Supported versions

Only the latest version gets security fixes. Update with `sudo boukarou update`.

## Reporting a vulnerability

Please don't open a public issue. Report it privately through [GitHub security advisories](https://github.com/toscani-tenekeu/boukarou/security/advisories/new).

Include the version, the steps to reproduce and the impact. You'll get an answer within a few days, and credit in the release notes if you want it.

## Design notes

- The panel controls LXD on the host. Only give accounts to people you would trust with a Linux root shell.
- Passwords are hashed with Argon2id. Sign-in is rate-limited, sessions can be revoked, and two-factor sign-in is available.
- Requests that change something need a custom header, which blocks cross-site attacks. The terminal only accepts connections from the panel's own page.
- Serve the panel over HTTPS (`BOUKAROU_DOMAIN`) when it's on the Internet.
