#!/bin/sh
# Installs cue on macOS or Linux:
#
#   curl -fsSL https://raw.githubusercontent.com/christopherlai/cue/main/install.sh | sh
#
# CUE_VERSION      the version to install, such as 0.1.0 (default: the latest)
# CUE_INSTALL_DIR  where to put cue (default: ~/.local/bin)

set -eu

fail() {
  echo "error: $*" >&2
  exit 1
}

# Everything is in a function that is called on the last line, so a download
# that is cut off does nothing.
main() {
  # The test points this at a local folder.
  releases=${CUE_RELEASES_URL:-https://github.com/christopherlai/cue/releases}
  dir=${CUE_INSTALL_DIR:-$HOME/.local/bin}

  case "$(uname -s) $(uname -m)" in
    "Darwin arm64") target=aarch64-apple-darwin ;;
    "Darwin x86_64") target=x86_64-apple-darwin ;;
    "Linux aarch64" | "Linux arm64") target=aarch64-unknown-linux-musl ;;
    "Linux x86_64") target=x86_64-unknown-linux-musl ;;
    *) fail "there is no cue download for $(uname -s) on $(uname -m), only for macOS and Linux on arm64 and x86_64" ;;
  esac
  archive=cue-$target.tar.gz

  if [ -n "${CUE_VERSION:-}" ]; then
    url=$releases/download/v${CUE_VERSION#v}
  else
    url=$releases/latest/download
  fi

  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp" "${new:-}"' EXIT
  trap 'exit 1' HUP INT TERM

  echo "Downloading $url/$archive"
  for file in "$archive" SHA256SUMS; do
    curl -fsSL -o "$tmp/$file" "$url/$file" ||
      fail "could not download $file. The versions you can install are listed at $releases"
  done

  # Linux has sha256sum, older Macs only have shasum. Both print the same line.
  sum=$(cd "$tmp" && if command -v sha256sum >/dev/null; then sha256sum "$archive"; else shasum -a 256 "$archive"; fi)
  grep -qxF "$sum" "$tmp/SHA256SUMS" ||
    fail "$archive does not match its checksum in SHA256SUMS, so it was not installed"
  tar -xzf "$tmp/$archive" -C "$tmp"

  mkdir -p "$dir"
  dir=$(cd "$dir" && pwd)
  # Copy first, then rename. This replaces an older cue in one step, even while
  # it is running.
  new=$dir/.cue.$$
  cp "$tmp/cue" "$new"
  version=$("$new" --version) || fail "the downloaded cue does not start on this system, so it was not installed"
  mv -f "$new" "$dir/cue"

  echo "Installed $version to $dir/cue"

  case ":$PATH:" in
    *":$dir:"*) ;;
    *)
      echo
      echo "$dir is not on your PATH. Add this line to your shell's startup file, such as ~/.zshrc or ~/.bashrc:"
      echo "  export PATH=\"$dir:\$PATH\""
      ;;
  esac

  first=$(command -v cue || true)
  if [ -n "$first" ] && [ "$first" != "$dir/cue" ]; then
    echo
    echo "warning: another cue comes first on your PATH: $first"
    echo "It may be an older copy or the CUE language. To run this one, put $dir before it on your PATH."
  fi

  echo
  echo "To use your prompts in the Rex terminal, run: \"$dir/cue\" rex install"
}

main
