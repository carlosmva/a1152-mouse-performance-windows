#!/bin/zsh
set -euo pipefail

app="${1:-}"
if [[ -z "$app" || ! -d "$app" ]]; then
  echo "usage: scripts/sign-mac-app.sh /path/to/A1152 Performance.app" >&2
  exit 1
fi

identity="${APPLE_SIGNING_IDENTITY:-Developer ID Application: Northeastern Software Services LLC (8H44FQT849)}"
if ! security find-identity -v -p codesigning | grep -F "$identity" >/dev/null; then
  echo "No codesigning identity named: $identity" >&2
  exit 1
fi

codesign --force --deep --sign "$identity" --identifier com.northeasternsoftware.a1152 "$app"
codesign --verify --deep --strict "$app"
echo "Signed $app"
