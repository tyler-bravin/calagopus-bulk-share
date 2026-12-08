#!/usr/bin/env bash
# Clones calagopus/panel into ./panel and copies the extension checked out in ./extension into it,
# where the panel keeps installed extensions:
#   backend/           -> panel/backend-extensions/<id>/        (plus Metadata.toml and LICENSE)
#   frontend/          -> panel/frontend/extensions/<id>/
#   migrations/        -> panel/database/extension-migrations/<id>/   (if present)
#
# PANEL_REF picks the panel tag or branch; `latest` (the default) is the newest release-* tag.
# Writes ref, package, id, crate and version to $GITHUB_OUTPUT when it is set.
set -euo pipefail

ref="${PANEL_REF:-latest}"
if [ "${ref}" = latest ]; then
  ref=$(git ls-remote --tags --refs https://github.com/calagopus/panel.git 'release-*' \
    | sed 's#.*refs/tags/##' | sort -V | tail -n 1)
fi
echo "Using calagopus/panel ${ref}"
git clone --quiet --depth 1 --branch "${ref}" https://github.com/calagopus/panel.git panel

package=$(python3 -c 'import tomllib; print(tomllib.load(open("extension/Metadata.toml", "rb"))["package_name"])')
id="${package//./_}"
backend="panel/backend-extensions/${id}"

cp -r extension/backend "${backend}"
cp extension/Metadata.toml "${backend}/"
[ -f extension/LICENSE ] && cp extension/LICENSE "${backend}/"
cp -r extension/frontend "panel/frontend/extensions/${id}"
rm -rf "panel/frontend/extensions/${id}/node_modules"
if [ -d extension/migrations ]; then
  mkdir -p panel/database/extension-migrations
  cp -r extension/migrations "panel/database/extension-migrations/${id}"
fi

read -r crate version < <(python3 -c 'import sys, tomllib; p = tomllib.load(open(sys.argv[1], "rb"))["package"]; print(p["name"], p["version"])' "${backend}/Cargo.toml")
echo "Staged ${package} ${version} as ${id} (crate ${crate})"

if [ -n "${GITHUB_OUTPUT:-}" ]; then
  {
    echo "ref=${ref}"
    echo "package=${package}"
    echo "id=${id}"
    echo "crate=${crate}"
    echo "version=${version}"
  } >> "${GITHUB_OUTPUT}"
fi
