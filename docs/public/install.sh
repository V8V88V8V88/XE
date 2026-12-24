#!/usr/bin/env bash
set -euo pipefail

REPO="V8V88V8V88/XE"
BINARY_NAME="xe"
INSTALL_DIR="${XE_INSTALL_DIR:-$HOME/.local/bin}"
VERSION="${XE_VERSION:-latest}"
TMP_DIR=""
RELEASE_PUBLIC_KEY="RWScf3TYmTGsFhvLm1c1xxovD8Hr3AU7cv1D9wFMxoKWk/Yo1LQvr6Vv"
SUMS_NAME="sha256sums.txt"

log() {
  printf '%s\n' "$1"
}

fail() {
  printf 'Install error: %s\n' "$1" >&2
  exit 1
}

need_cmd() {
  command -v "$1" >/dev/null 2>&1
}

append_path_line() {
  local rc_file="$1"
  local install_dir="$2"

  if [ ! -f "$rc_file" ]; then
    touch "$rc_file"
  fi

  if grep -Fqs "$install_dir" "$rc_file"; then
    return 0
  fi

  printf '\n# Added by XE installer\nexport PATH="%s:$PATH"\n' "$install_dir" >> "$rc_file"
}

maybe_update_path() {
  local install_dir="$1"
  local updated=1

  # Update all common shell config files that exist
  for rc_file in "$HOME/.zshrc" "$HOME/.bashrc" "$HOME/.bash_profile" "$HOME/.profile"; do
    if [ -f "$rc_file" ]; then
      append_path_line "$rc_file" "$install_dir"
      log "Added PATH entry to ${rc_file}"
      updated=0
    fi
  done

  # If none of the files existed, fall back to creating one based on the shell
  if [ "$updated" -eq 1 ]; then
    local fallback=""
    case "$(basename "${SHELL:-}")" in
      zsh) fallback="$HOME/.zshrc" ;;
      bash)
        if [ "$(detect_os)" = "darwin" ]; then
          fallback="$HOME/.bash_profile"
        else
          fallback="$HOME/.bashrc"
        fi
        ;;
      *) fallback="$HOME/.profile" ;;
    esac

    append_path_line "$fallback" "$install_dir"
    log "Added PATH entry to ${fallback}"
  fi

  log "Open a new terminal to start using XE."
  return 0
}

cleanup() {
  if [ -n "${TMP_DIR}" ] && [ -d "${TMP_DIR}" ]; then
    rm -rf "${TMP_DIR}"
  fi
}

detect_os() {
  case "$(uname -s)" in
    Linux) printf 'linux' ;;
    Darwin) printf 'darwin' ;;
    FreeBSD) printf 'freebsd' ;;
    *)
      fail "unsupported operating system. Use GitHub Releases for manual installation."
      ;;
  esac
}

detect_arch() {
  case "$(uname -m)" in
    x86_64|amd64) printf 'x86_64' ;;
    arm64|aarch64) printf 'aarch64' ;;
    riscv64) printf 'riscv64gc' ;;
    *)
      fail "unsupported CPU architecture. Use GitHub Releases for manual installation."
      ;;
  esac
}

asset_name_for() {
  local os="$1"
  local arch="$2"

  case "${os}:${arch}" in
    linux:x86_64) printf 'xe-x86_64-linux.tar.gz' ;;
    linux:aarch64) printf 'xe-aarch64-linux.tar.gz' ;;
    linux:riscv64gc) printf 'xe-riscv64gc-linux.tar.gz' ;;
    darwin:x86_64) printf 'xe-x86_64-darwin.tar.gz' ;;
    darwin:aarch64) printf 'xe-aarch64-darwin.tar.gz' ;;
    freebsd:x86_64) printf 'xe-x86_64-freebsd.tar.gz' ;;
    *)
      fail "no prebuilt XE binary is published for ${os}/${arch} yet."
      ;;
  esac
}

old_asset_name_for() {
  case "$1" in
    xe-x86_64-linux.tar.gz) printf 'xe-x86_64-unknown-linux-gnu.tar.gz' ;;
    xe-x86_64-darwin.tar.gz) printf 'xe-x86_64-apple-darwin.tar.gz' ;;
    xe-aarch64-darwin.tar.gz) printf 'xe-aarch64-apple-darwin.tar.gz' ;;
    xe-x86_64-freebsd.tar.gz) printf 'xe-x86_64-unknown-freebsd.tar.gz' ;;
  esac
}

try_download() {
  local url="$1"
  local output="$2"

  if need_cmd curl; then
    curl -fsSL "$url" -o "$output"
  elif need_cmd wget; then
    wget -nv --timeout=10 --tries=3 -O "$output" "$url" 2>/dev/null
  else
    fail "curl or wget is required to download XE."
  fi
}

download() {
  try_download "$1" "$2" || fail "failed to download ${1}. Check that the requested XE release exists and is publicly accessible."
}

sha256_of() {
  if need_cmd sha256sum; then
    sha256sum "$1" | awk '{ print $1 }'
  elif need_cmd shasum; then
    shasum -a 256 "$1" | awk '{ print $1 }'
  elif need_cmd sha256; then
    sha256 -q "$1"
  else
    fail "sha256sum, shasum or sha256 is required to check the download."
  fi
}

verify_download() {
  local archive="$1"
  local asset="$2"
  local sums="$3"
  local expected
  local actual

  if need_cmd minisign && [ -f "${sums}.minisig" ]; then
    local signed_for
    signed_for="$(minisign -V -Q -P "$RELEASE_PUBLIC_KEY" -m "$sums" -x "${sums}.minisig")" \
      || fail "${SUMS_NAME} is not signed with XE's release key. Do not use this download."
    [ "$signed_for" = "xe ${VERSION}" ] \
      || fail "the signature is for \"${signed_for}\", not \"xe ${VERSION}\". Do not use this download."
    log "Signature verified for ${signed_for}."
  elif need_cmd minisign; then
    log "This release is not signed, so only the checksum was checked."
  else
    log "minisign is not installed, so only the checksum was checked. Install minisign to check the signature too."
  fi

  expected="$(awk -v name="$asset" '$2 == name || $2 == "*" name { print $1; exit }' "$sums")"
  [ -n "$expected" ] || fail "${SUMS_NAME} has no entry for ${asset}."
  actual="$(sha256_of "$archive")"
  [ "$expected" = "$actual" ] || fail "the checksum of ${asset} does not match ${SUMS_NAME}. Do not use this download."
  log "Checksum verified."
}

resolve_latest_tag() {
  local url
  local body
  local tag
  local api="https://api.github.com/repos/${REPO}/releases/latest"

  if need_cmd curl; then
    url="$(curl -fsSLI -o /dev/null -w '%{url_effective}' "https://github.com/${REPO}/releases/latest" 2>/dev/null)" || url=""
    case "$url" in
      */releases/tag/v*)
        printf '%s' "${url##*/releases/tag/}"
        return 0
        ;;
    esac
    body="$(curl -fsSL "$api" 2>/dev/null)" || return 1
  elif need_cmd wget; then
    body="$(wget -nv --timeout=10 --tries=3 -O- "$api" 2>/dev/null)" || return 1
  else
    return 1
  fi

  tag="$(printf '%s\n' "$body" | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\(v[^"]*\)".*/\1/p' | head -n 1)"
  [ -n "$tag" ] || return 1
  printf '%s' "$tag"
}

main() {
  need_cmd tar || fail "tar is required to extract XE."

  local os
  local arch
  local asset
  local old_asset
  local base_url
  local archive_path

  os="$(detect_os)"
  arch="$(detect_arch)"
  asset="$(asset_name_for "$os" "$arch")"

  if [ "$VERSION" = "latest" ]; then
    VERSION="$(resolve_latest_tag)" \
      || fail "cannot find the latest XE release. Set XE_VERSION to a release tag, such as XE_VERSION=v0.3.2."
  fi
  base_url="https://github.com/${REPO}/releases/download/${VERSION}"

  TMP_DIR="$(mktemp -d)"
  trap cleanup EXIT

  download "${base_url}/${SUMS_NAME}" "${TMP_DIR}/${SUMS_NAME}"
  old_asset="$(old_asset_name_for "$asset")"
  if [ -n "$old_asset" ] && ! grep -Fq "$asset" "${TMP_DIR}/${SUMS_NAME}"; then
    asset="$old_asset"
  fi
  archive_path="${TMP_DIR}/${asset}"
  log "Downloading ${asset} (${VERSION})..."
  download "${base_url}/${asset}" "$archive_path"
  if need_cmd minisign && ! try_download "${base_url}/${SUMS_NAME}.minisig" "${TMP_DIR}/${SUMS_NAME}.minisig" 2>/dev/null; then
    rm -f "${TMP_DIR}/${SUMS_NAME}.minisig"
    [ "${XE_ALLOW_UNSIGNED:-}" = "1" ] \
      || fail "this XE release has no signature, so it cannot be verified. Set XE_ALLOW_UNSIGNED=1 to install it with only the checksum check."
  fi
  verify_download "$archive_path" "$asset" "${TMP_DIR}/${SUMS_NAME}"

  mkdir -p "$INSTALL_DIR"
  tar -xzf "$archive_path" -C "$TMP_DIR"
  install -m 0755 "${TMP_DIR}/${BINARY_NAME}" "${INSTALL_DIR}/${BINARY_NAME}"

  log "Installed XE to ${INSTALL_DIR}/${BINARY_NAME}"

  if ! printf '%s' "${PATH}" | tr ':' '\n' | grep -Fxq "$INSTALL_DIR"; then
    if ! maybe_update_path "$INSTALL_DIR"; then
      log "Add ${INSTALL_DIR} to your PATH if it is not already available in new shells."
    fi
  fi

  if command -v rustc >/dev/null 2>&1; then
    log "Run 'xe setup' to check that Rust is ready, then 'xe help' to get started."
  else
    log "XE builds programs with Rust, and 'rustc' was not found on your PATH. Run 'xe setup' to check for Rust and install it if needed."
  fi
}

main "$@"
