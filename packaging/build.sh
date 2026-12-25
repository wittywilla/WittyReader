#!/usr/bin/env bash
# Builds the app with everything it needs beside it: packaging/build.sh <output folder>
#   <output>/wittyreader[.exe]   the program
#   <output>/modules/<id>/       each reader, built for this system, with its credits
#   <output>/credits/            what the app itself is made with, and the licences
#   <output>/dictionaries/       the English dictionary, with its notice
# It needs Rust, Node.js 26, git, unzip and, on Linux, musl-tools, and nothing on the computer the app is for. packaging/modules.txt says which readers.
# MODULES=<folder> takes their code from there (a folder WittyPDF and so on) instead of fetching it.
set -euo pipefail
mkdir -p "$1"
out=$(cd "$1" && pwd)
cd "$(dirname "$0")/.."
root=$PWD
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
sdk=$(sed -n 's/^witty-app = .*rev = "\([0-9a-f]*\)".*/\1/p' Cargo.toml)
from=$(sed -n 's/^witty-app = .*git = "\([^"]*\)".*/\1/p' Cargo.toml)
target=${CARGO_TARGET_DIR:-$root/target}
exe=; [ "${OS:-}" != Windows_NT ] || exe=.exe

cargo build --locked --release -p wittyreader-app
rm -rf "${out:?}/modules" "${out:?}/credits" "${out:?}/dictionaries"
mkdir -p "$out/modules" "$out/dictionaries"
cp dictionaries/en.wittydict dictionaries/NOTICE "$out/dictionaries/"
cp "$target/release/wittyreader$exe" "$out/"
cargo run --locked --release -p wittyreader-app --example credits -- "$out/credits"

# The SDK's own tool packs a module as a server gets it: checked, and with the licences of all it is made with.
if [ -z "${WITTY:-}" ]; then
	cargo install --locked --git "$from" --rev "$sdk" --root "$work/tools" witty-cli
	WITTY="$work/tools/bin/witty$exe"
fi
# On Linux the readers' programs are static, so they run on every Linux.
[ "$(uname -s)" != Linux ] || rustup target add "$(uname -m)-unknown-linux-musl"
while read -r id url commit; do
	case $id in ''|'#'*) continue ;; esac
	name=${url##*/}
	if [ -n "${MODULES:-}" ]; then
		code=$MODULES/$name
	else
		code=$work/$name
		git init -q "$code"
		git -C "$code" fetch -q --depth 1 "$url" "$commit"
		git -C "$code" checkout -q FETCH_HEAD
	fi
	# Its pages, for a server. The app draws books itself, but a package is one and the same for both.
	if [ -f "$code/package.json" ]; then
		(cd "$code" && npm ci --ignore-scripts --no-audit --no-fund && npm run build)
	fi
	"$WITTY" -C "$code" pack --out "$work/packages"
	mkdir -p "$out/modules/$id"
	unzip -q "$work/packages/$id"-*.wmod -d "$out/modules/$id"
	chmod +x "$out/modules/$id"/bin/*/*
done < <(tr -d '\r' < packaging/modules.txt) # git on Windows may give the list Windows line ends
cp LICENSE NOTICE "$out/"
sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1 > "$out/version"
echo "$out"
