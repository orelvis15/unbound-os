#!/usr/bin/env bash
# Prepara un host Ubuntu 24.04 (nativo o WSL2) para compilar Unbound OS.
# Ejecutar como root:
#
#   sudo bash scripts/host-setup-ubuntu.sh [usuario]
#
# Instala las dependencias de compilación de AOSP y `repo`, y crea el usuario
# de compilación si no existe (por defecto `builder`). En WSL2 además deja ese
# usuario como predeterminado, activa systemd y quita la ruta de Windows del
# PATH (rutas con espacios y búsquedas lentas en /mnt/c).
set -euo pipefail

user="${1:-builder}"
[[ $EUID -eq 0 ]] || { echo "ejecutar como root" >&2; exit 1; }

export DEBIAN_FRONTEND=noninteractive
apt-get update -q
# Lista de https://source.android.com/docs/setup/start/requirements más lo que
# usan repo, los parches y las herramientas de GrapheneOS.
apt-get install -y -q --no-install-recommends \
  git git-lfs gnupg flex bison build-essential zip unzip curl ca-certificates \
  zlib1g-dev libc6-dev-i386 x11proto-core-dev libx11-dev lib32z1-dev \
  libgl1-mesa-dev libxml2-utils xsltproc fontconfig \
  python3 python-is-python3 rsync openssl libssl-dev bc cpio \
  repo procps psmisc tmux

if ! id "$user" >/dev/null 2>&1; then
  useradd -m -s /bin/bash "$user"
fi

# repo init pide nombre, correo y colores la primera vez; un nombre neutro
# basta porque nada se publica desde este árbol.
su - "$user" -c '
  git config --global user.name  >/dev/null || git config --global user.name  "Unbound Builder"
  git config --global user.email >/dev/null || git config --global user.email "builder@unbound.invalid"
  git config --global color.ui false
'

if grep -qi microsoft /proc/sys/kernel/osrelease 2>/dev/null; then
  cat > /etc/wsl.conf <<EOF
[boot]
systemd=true

[user]
default=$user

[interop]
appendWindowsPath=false
EOF
  echo "WSL: /etc/wsl.conf escrito; aplicar con 'wsl --terminate <distro>' desde Windows"
fi

echo "listo: usuario $user, repo en $(command -v repo)"
