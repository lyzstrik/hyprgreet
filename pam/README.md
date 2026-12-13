# PAM configuration

hyprgreet authenticates through two PAM services:

| File | Used by | Installed by |
| --- | --- | --- |
| `/etc/pam.d/greetd` | `hyprgreet` login greeter (via greetd) | greetd; copy `pam/greetd` from this repo manually |
| `/etc/pam.d/hyprgreet-lock` | `hyprgreet --lock` (password path) | the package (`pam/hyprgreet-lock`) |

If `/etc/pam.d/hyprgreet-lock` is missing, the lock screen falls back to `system-auth`.

## `/etc/pam.d/greetd`

The reference stack in [`greetd`](greetd) tries the fingerprint first, then the password:

```pam
auth       required     pam_securetty.so
auth       requisite    pam_nologin.so
auth       [success=1 default=ignore] pam_exec.so quiet /usr/lib/hyprgreet/check-password-only
auth       sufficient   pam_fprintd.so max-tries=3 timeout=10
auth       include      system-local-login
account    include      system-local-login
session    include      system-local-login
```

`check-password-only` skips `pam_fprintd` when the user picked **Password** in the greeter,
so typing a password never waits for the fingerprint timeout.

## `/etc/pam.d/hyprgreet-lock`

Password only. The lock screen talks to fprintd over D-Bus itself, so `pam_fprintd` must
**not** be added here:

```pam
auth        include     system-auth
account     include     system-auth
```

## Lockout with `pam_faillock`

Arch enables `pam_faillock` in `system-auth` by default (3 failures, 10 minutes). Both
services include it, and hyprgreet shows faillock's countdown (for example
`9 minutes left to unlock`) instead of a generic error. Tune it in `/etc/security/faillock.conf`:

```ini
deny = 5
unlock_time = 300
```

Unlock a user early with `faillock --user user --reset`.

## Optional: FIDO2 / YubiKey (`pam_u2f`)

Install `pam-u2f`, then register a key as the user who logs in:

```sh
mkdir -p ~/.config/Yubico
pamu2fcfg > ~/.config/Yubico/u2f_keys
```

Add **one** of these lines. Keep a root shell open while testing, so a typo cannot lock you out.

Passwordless login (key instead of fingerprint or password): in `/etc/pam.d/greetd`, directly
above the `pam_exec.so` line. Never put it between `pam_exec.so` and `pam_fprintd.so`:
`[success=1]` skips exactly one line.

```pam
auth       sufficient   pam_u2f.so cue nouserok
```

Second factor (password **and** key), for either file: after the last `auth` line:

```pam
auth       required     pam_u2f.so cue nouserok
```

- `cue` makes PAM send "Please touch the device." The greeter shows it as a calm
  scanning state (pulsing ring), not as a warning.
- `nouserok` lets users without a registered key log in as before. Drop it to require a key
  for everyone.
- On the lock screen the touch prompt is not shown: after the password, the status stays
  on "Verifying..." until you touch the key.
