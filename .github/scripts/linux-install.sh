#!/usr/bin/env bash
set -euo pipefail

archive="$(realpath "$1")"
shift
repo="$(cd "$(dirname "$0")/../.." && pwd)"
work="$(mktemp -d)"
asset="$(basename "$archive")"
version="v$(sed -n 's/^version = "\(.*\)"/\1/p' "$repo/Cargo.toml" | head -n 1)"

mkdir -p "$work/release" "$work/shim" "$work/home"
cp "$archive" "$work/release/"
(cd "$work/release" && sha256sum "$asset" > sha256sums.txt)

export REAL_CURL RELEASE_FILES="$work/release"
REAL_CURL="$(command -v curl)"
cat > "$work/shim/curl" <<'SHIM'
#!/usr/bin/env bash
for argument in "$@"; do
  case "$argument" in
    https://github.com/V8V88V8V88/XE/releases/download/*)
      [ "$3" = "-o" ] || exit 2
      exec cp "$RELEASE_FILES/${argument##*/}" "$4"
      ;;
  esac
done
exec "$REAL_CURL" "$@"
SHIM
chmod +x "$work/shim/curl"

unset CARGO_HOME RUSTUP_HOME RUSTUP_TOOLCHAIN
export HOME="$work/home" XE_VERSION="$version" XE_ALLOW_UNSIGNED=1
export PATH="$work/shim:/usr/local/bin:/usr/bin:/bin"
if command -v rustc; then
  echo "FAILED: Rust is already on PATH"
  exit 1
fi

bash "$repo/docs/public/install.sh"
xe="$HOME/.local/bin/xe"
[ "$("$xe" --version)" = "xe version ${version#v}" ]
echo "ok: the install script installs $asset"

"$xe" setup -y
echo "ok: xe setup installs Rust and builds a program"

if [ "$#" -eq 0 ]; then
  set -- "$repo"/tests/golden/*.xe
else
  set -- "${@/#/$repo/tests/golden/}"
fi
for program in "$@"; do
  status=0
  "$xe" run "$program" > "$work/output" 2> "$work/errors" < /dev/null || status=$?
  if [ -s "$work/errors" ]; then
    { echo "--- errors"; cat "$work/errors"; } >> "$work/output"
  fi
  [ "$status" -eq 0 ] || echo "--- exit code $status" >> "$work/output"
  sed -i "s|$repo/tests/golden/||g" "$work/output"
  diff "${program%.xe}.out" "$work/output"
  echo "ok: $(basename "$program")"
done
rm -rf "$work"
