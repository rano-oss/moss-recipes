# moss-recipes (IME dogfood)

Priority-100 moss packages for the COSMIC xx-im / IME stack.
GitHub Actions (ubuntu-latest + boulder from os-tools) builds `.stone`
packages and publishes an indexed repo to GitHub Pages (repo is public so
Pages works on the free plan).

CI only rebuilds recipes whose paths changed (or those passed to
`workflow_dispatch`); other stones are reused from the live Pages repo.

## Install on another AerynOS machine

```bash
sudo moss repo add ime https://rano-oss.github.io/moss-recipes/x86_64/stone.index -p 100
sudo moss sync -u
sudo moss install -y pinyinwl chewingwl cosmic-comp cosmic-applets cosmic-session
```

`pinyinwl-data` / `libchewing-data` install as rundeps.

### `input_method_map` registration

Cosmic uses **one** `input_method_map`. Each IME upserts its own layout key
into that file (no `input_method_map.d/` fragments on the system):

- `pinyinwl` → `/usr/libexec/pinyinwl/register-input-method-map` + moss trigger
- `chewingwl` → `/usr/libexec/chewingwl/register-input-method-map` + moss trigger

The entry is hardcoded in the script; install vs remove is keyed off whether
`/usr/bin/pinyinwl` or `/usr/bin/chewingwl` exists. Either package installs
alone without path clashes.

- no map yet → create with that layout only
- map exists → upsert that layout key; leave other keys alone
- IME removed → drop only that layout key

Applies to the system default under `/usr/share/cosmic/...` and any existing
`~/.config/cosmic/com.system76.CosmicComp/v1/`. You still need matching xkb
layouts (`cn` / `tw`).

`active_layout` is runtime state written by cosmic-comp when you switch
layouts — not something the IME packages install.

## Packages

| Package | Source |
|---------|--------|
| `pinyinwl` | `rano-oss/pinyinwl` (xx-im); upserts layout `cn` |
| `chewingwl` | `rano-oss/chewingwl` (xx-im); upserts layout `tw` |
| `pinyinwl-data` | lexicon tarball (rundep of pinyinwl) |
| `libchewing-data` | chewing tables tarball (rundep of chewingwl) |
| `cosmic-comp` | `rano-oss/cosmic-comp` `experimental/xx-im-preedit-start` |
| `cosmic-applets` | `rano-oss/cosmic-applets` `input-method-unstable-v3` |
| `cosmic-session` | `rano-oss/cosmic-session` `input-method-unstable-v3` |
| `cosmic-settings` | Local dogfood tarball of `Public/cosmic-settings` + `Public/nmrs` (native NM editor + fingerprint enroll) |
| `fprintd` / `fprintd-pam` | Local dogfood of `Public/fprintd-rs` (Rust daemon replaces C fprintd; ticket helper for dual-auth) |
| `cosmic-greeter` | Local dogfood of `Public/cosmic-greeter` (parallel password + fingerprint lock/login) |

Release numbers are `1000+` so they stay ahead of distro releases with the same version.

### `cosmic-settings` (native connection editor)

```bash
just package cosmic-settings   # packs working trees, boulder-builds, indexes local repo
sudo moss repo update
sudo moss pkg add cosmic-settings
sudo moss sync -uy
# Now safe — stock cosmic-settings no longer pulls this in:
sudo moss pkg remove nm-connection-editor
```

### Fingerprint stack (`fprintd` + `cosmic-greeter` + settings)

Replaces stock C `fprintd` with Rust `fprintd-rs`, and ships the dual-auth greeter/locker + Settings enroll UI. Local repo priority 100 survives `moss sync`.

```bash
just package fprintd           # daemon + CLI + pam + ticket helper
just package cosmic-greeter    # greeter/locker + PAM ticket stack
just package cosmic-settings   # Users → fingerprint enroll page
sudo moss repo update
sudo moss pkg add fprintd fprintd-pam cosmic-greeter cosmic-settings
sudo moss sync -uy
sudo systemctl daemon-reload
sudo systemd-tmpfiles --create
sudo systemctl restart fprintd || sudo systemctl restart fprintd-rs || true
```

After a normal upstream sync pulls stock packages back: `just reapply`.

## Local builds (AerynOS)

```bash
just package pinyinwl          # build + publish one
just all                       # full stack into ~/.cache/local_repo/x86_64
just reapply                   # after a normal moss update pulled stock packages back
```

When upstream commits move, bump `ref:` / `release:` in the relevant `stone.yaml`
and push — only that recipe rebuilds in CI.
