#!/bin/bash
# Notas de una versión: notas.sh <etiqueta anterior o nada>. La primera sección de NOVEDADES.md si es
# nueva; si no se ha tocado desde la versión anterior, los cambios que han entrado, sin los de la CI.
set -eu
previous=${1:-}
section() { awk '/^## /{n++} n==1 && !/^## /' | sed -e '/./,$!d'; }
now=$(section < NOVEDADES.md)
before=
if [ -n "$previous" ]; then
  git fetch -q --filter=blob:none origin "refs/tags/$previous:refs/tags/$previous" 2>/dev/null || true
  git fetch -q --unshallow --filter=blob:none 2>/dev/null || true
  before=$(git show "$previous:NOVEDADES.md" 2>/dev/null | section || true)
fi
if [ -n "$now" ] && [ "$now" != "$before" ]; then
  printf '%s\n' "$now"
elif [ -n "$previous" ]; then
  git log --no-merges --format='- %s' "$previous..HEAD" | grep -vE '^- (CI|Prueba|README)' || echo 'Arreglos internos y de las pruebas.'
fi
if [ -n "$previous" ]; then
  printf '\n[Todos los cambios desde %s](https://github.com/%s/compare/%s...%s)\n' "$previous" "${GITHUB_REPOSITORY:-Anoth3rHellsing/Light_Desktop}" "$previous" "${APP_VERSION:+v$APP_VERSION}"
fi
