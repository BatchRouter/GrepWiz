#!/bin/sh

set -eu

if [ "$#" -ne 1 ] || ! printf '%s\n' "$1" | grep -Eq '^v[0-9]+\.[0-9]+\.[0-9]+$'; then
    printf 'Usage: sh install.sh vMAJOR.MINOR.PATCH\n' >&2
    exit 2
fi
case "$1" in
    *[!v.0-9]*) printf 'Usage: sh install.sh vMAJOR.MINOR.PATCH\n' >&2; exit 2 ;;
esac

case "$(uname -s):$(uname -m)" in
    Linux:x86_64) target=x86_64-unknown-linux-gnu ;;
    Linux:aarch64) target=aarch64-unknown-linux-gnu ;;
    Darwin:x86_64) target=x86_64-apple-darwin ;;
    Darwin:arm64) target=aarch64-apple-darwin ;;
    *) printf 'GrepWiz has no portable package for this platform.\n' >&2; exit 1 ;;
esac

version=${1#v}
archive="grepwiz-$version-$target.tar.gz"
release="https://github.com/BatchRouter/GrepWiz/releases/download/$1"
bin_dir=${XDG_BIN_HOME:-${HOME:?Set HOME or XDG_BIN_HOME}/.local/bin}
case "$bin_dir" in
    /*) ;;
    *) printf 'The installation directory must be an absolute path.\n' >&2; exit 1 ;;
esac

download() {
    curl -q --proto '=https' --proto-redir '=https' --fail --silent --show-error \
        --location --retry 3 --output "$1" "$2"
}

scratch=$(mktemp -d "${TMPDIR:-/tmp}/grepwiz-install.XXXXXXXX")
staged=
staged_compat=
trap 'rm -rf "$scratch"; if [ -n "$staged" ]; then rm -f "$staged"; fi; if [ -n "$staged_compat" ]; then rm -f "$staged_compat"; fi' 0
trap 'exit 1' HUP INT TERM
download "$scratch/SHA256SUMS" "$release/SHA256SUMS"

digest=$(awk -v archive="$archive" '$2 == archive { print $1 }' "$scratch/SHA256SUMS")
case "$digest" in
    ''|*[!0-9a-f]*) printf 'Invalid or missing checksum for %s.\n' "$archive" >&2; exit 1 ;;
esac
if [ "${#digest}" -ne 64 ]; then
    printf 'Invalid checksum for %s.\n' "$archive" >&2
    exit 1
fi

download "$scratch/$archive" "$release/$archive"
if command -v sha256sum >/dev/null 2>&1; then
    actual=$(sha256sum < "$scratch/$archive")
elif command -v shasum >/dev/null 2>&1; then
    actual=$(shasum -a 256 < "$scratch/$archive")
else
    printf 'Install sha256sum or shasum to verify the download.\n' >&2
    exit 1
fi
if [ "${actual%% *}" != "$digest" ]; then
    printf 'Checksum mismatch for %s.\n' "$archive" >&2
    exit 1
fi

case "$version" in
    0.1.*) set -- grepwiz ;;
    *) set -- gwz grepwiz ;;
esac
tar -xzf "$scratch/$archive" -C "$scratch" "$@"
for command in "$@"; do
    if [ "$("$scratch/$command" --version)" != "$command $version" ]; then
        printf 'The downloaded executable did not report %s %s.\n' "$command" "$version" >&2
        exit 1
    fi
    if [ -d "$bin_dir/$command" ]; then
        printf 'The installation destination %s is a directory.\n' "$bin_dir/$command" >&2
        exit 1
    fi
done

mkdir -p "$bin_dir"
staged_compat=$(mktemp "$bin_dir/.grepwiz.XXXXXXXX")
install -m 755 "$scratch/grepwiz" "$staged_compat"
if [ "$1" = gwz ]; then
    staged=$(mktemp "$bin_dir/.gwz.XXXXXXXX")
    install -m 755 "$scratch/gwz" "$staged"
fi
mv -f "$staged_compat" "$bin_dir/grepwiz"
staged_compat=
printf 'Installed %s\n' "$bin_dir/grepwiz"
if [ -n "$staged" ]; then
    mv -f "$staged" "$bin_dir/gwz"
    staged=
    printf 'Installed %s\n' "$bin_dir/gwz"
fi
