#!/usr/bin/env bash
# PortoCraft — instalador Linux (one-liner):
#   curl -fsSL https://raw.githubusercontent.com/raillen/web-process/main/install.sh | bash
# Uso: install.sh [versao]   (ex.: v0.01; sem argumento pega a ultima release)
set -euo pipefail

REPO="raillen/web-process"
VERSION="${1:-latest}"

case "$(uname -m)" in
  x86_64|amd64) ARCH="x86_64" ;;
  *) echo "PortoCraft: arquitetura nao suportada ($(uname -m)). So ha binario Linux x86_64." >&2; exit 1 ;;
esac
[ "$(uname -s)" = "Linux" ] || { echo "PortoCraft: este instalador e para Linux. No Windows use install.ps1." >&2; exit 1; }

command -v curl >/dev/null || { echo "PortoCraft: instale o curl e rode de novo." >&2; exit 1; }
command -v sha256sum >/dev/null || { echo "PortoCraft: instale o coreutils (sha256sum) e rode de novo." >&2; exit 1; }

if [ "$VERSION" = "latest" ]; then
  URL="$(curl -fsSL -o /dev/null -w '%{url_effective}' "https://github.com/$REPO/releases/latest")"
  VERSION="$(basename "$URL")"
fi

ASSET="portocraft-$VERSION-linux-$ARCH.tar.gz"
BASE="https://github.com/$REPO/releases/download/$VERSION"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

echo "PortoCraft $VERSION ($ARCH) — baixando $ASSET"
curl -fL --progress-bar -o "$TMP/$ASSET" "$BASE/$ASSET"

if curl -fsSL -o "$TMP/SHA256SUMS" "$BASE/SHA256SUMS"; then
  (cd "$TMP" && grep "  $ASSET\$" SHA256SUMS | sha256sum -c -)
else
  echo "PortoCraft: SHA256SUMS nao encontrado; instalando sem verificar checksum." >&2
fi

BIN_DIR="${XDG_BIN_HOME:-$HOME/.local/bin}"
DESKTOP_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
ICON_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/512x512/apps"
mkdir -p "$BIN_DIR" "$DESKTOP_DIR"

tar -xzf "$TMP/$ASSET" -C "$TMP"
install -m 0755 "$TMP/portocraft" "$BIN_DIR/portocraft"

# Icone (falha nao bloqueia a instalacao)
mkdir -p "$ICON_DIR"
if ! curl -fsSL -o "$ICON_DIR/portocraft.png" \
  "https://raw.githubusercontent.com/$REPO/$VERSION/assets/icon-512.png" 2>/dev/null; then
  rm -f "$ICON_DIR/portocraft.png"
fi

cat > "$DESKTOP_DIR/portocraft.desktop" <<EOF
[Desktop Entry]
Type=Application
Version=1.0
Name=PortoCraft
Comment=Gerenciador de processos web e portas
Exec=$BIN_DIR/portocraft
Icon=portocraft
Terminal=false
Categories=Utility;System;Monitor;
StartupWMClass=portocraft
EOF

command -v update-desktop-database >/dev/null && update-desktop-database "$DESKTOP_DIR" 2>/dev/null || true

echo "PortoCraft instalado em $BIN_DIR/portocraft"
case ":$PATH:" in
  *":$BIN_DIR:"*) ;;
  *) echo "AVISO: $BIN_DIR nao esta no PATH. Adicione com: echo 'export PATH=\"$BIN_DIR:\$PATH\"' >> ~/.bashrc" ;;
esac
echo "Para abrir: portocraft   (ou pelo menu de aplicativos)"
