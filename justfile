# Build / publish moss packages for the IME dogfood stack.
set quiet

boulder := env('BOULDER', 'boulder')
boulder_args := env('BOULDER_ARGS', '')
profile := env('BOULDER_PROFILE', 'local-x86_64')
local_repo := env('LOCAL_REPO', env('HOME') / '.cache/local_repo/x86_64')
recipes := "pinyinwl-data libchewing-data pinyinwl chewingwl cosmic-comp cosmic-applets oo7 oo7-ssh-agent cosmic-session cosmic-desktop cosmic-settings cosmic-settings-daemon gvfs-smb cosmic-files cosmic-edit fprintd cosmic-osd cosmic-greeter xdg-desktop-portal-cosmic cosmic-ext-flux"
pkgs := "pinyinwl chewingwl cosmic-comp cosmic-applets oo7 oo7-pam oo7-portal oo7-ssh-agent cosmic-session cosmic-desktop cosmic-settings cosmic-settings-daemon gvfs-smb cosmic-files cosmic-edit fprintd fprintd-pam cosmic-osd cosmic-greeter xdg-desktop-portal-cosmic cosmic-ext-flux"

# Expand __RECIPE_DIR__ / __SHA256__ placeholders, then boulder-build one recipe
build name:
    #!/usr/bin/env bash
    set -euo pipefail
    dir="{{ justfile_directory() / name }}"
    cd "$dir"

    if [[ "{{ name }}" == "cosmic-settings" || "{{ name }}" == "cosmic-settings-daemon" || "{{ name }}" == "gvfs-smb" || "{{ name }}" == "cosmic-files" || "{{ name }}" == "cosmic-edit" || "{{ name }}" == "fprintd" || "{{ name }}" == "cosmic-osd" || "{{ name }}" == "cosmic-greeter" || "{{ name }}" == "xdg-desktop-portal-cosmic" ]]; then
      bash ./pack-dogfood.sh
    fi

    recipe=stone.yaml
    if grep -qE '__RECIPE_DIR__|__SHA256__' stone.yaml; then
      recipe="$(mktemp ./stone.XXXXXX.yaml)"
      sed "s|__RECIPE_DIR__|${dir}|g" stone.yaml > "$recipe"
      if grep -q '__SHA256__' "$recipe"; then
        sha="$(awk '{print $1}' dogfood.sha256)"
        sed -i "s|__SHA256__|${sha}|g" "$recipe"
      fi
      trap 'rm -f "$recipe"' EXIT
    fi
    {{ boulder }} {{ boulder_args }} build -y -u -p {{ profile }} "$recipe"

# Move built .stone files from a recipe dir into the local repo and reindex
publish name:
    #!/usr/bin/env bash
    set -euo pipefail
    shopt -s nullglob
    mkdir -p "{{ local_repo }}"
    stones=({{ justfile_directory() / name }}/*.stone)
    if (( ${#stones[@]} == 0 )); then
      echo "no .stone files in {{ name }}" >&2
      exit 1
    fi
    mv -v "${stones[@]}" "{{ local_repo }}/"
    moss index -i "{{ local_repo }}"
    echo "published {{ name }} → {{ local_repo }}"

# Build + publish one package
package name: (build name) (publish name)

# Build + publish the full IME stack (data first, then apps, then cosmic)
all:
    #!/usr/bin/env bash
    set -euo pipefail
    cd "{{ justfile_directory() }}"
    for name in {{ recipes }}; do
      echo "=== packaging $name ==="
      just package "$name"
    done

# Reindex local repo only
index:
    #!/usr/bin/env bash
    set -euo pipefail
    mkdir -p "{{ local_repo }}"
    moss index -i "{{ local_repo }}"

# List stones in the local repo
ls-local:
    ls -lah "{{ local_repo }}"

# After upstream moss updates: re-sync so local priority-100 stones win
reapply:
    #!/usr/bin/env bash
    set -euo pipefail
    sudo moss repo update
    sudo moss pkg add {{ pkgs }}
    sudo moss sync -u -y
    moss pkg list -i | rg 'pinyinwl|chewingwl|cosmic-comp|cosmic-session|cosmic-desktop|cosmic-applets|cosmic-settings|cosmic-settings-daemon|libchewing-data|pinyinwl-data|gvfs-smb|cosmic-files|cosmic-edit|fprintd|cosmic-osd|cosmic-greeter|oo7|xdg-desktop-portal-cosmic|cosmic-ext-flux'
