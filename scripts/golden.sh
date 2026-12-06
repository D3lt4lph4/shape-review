#!/usr/bin/env bash
# The safety net of a reorganisation of the readers: what the program writes for fixed commits of
# two real repositories must stay the same, byte for byte. Run in the development container:
# bash scripts/dev.sh bash scripts/golden.sh check
#
#   scripts/golden.sh baseline   write the outputs of the program as it is now into target/golden/baseline
#   scripts/golden.sh check      write them again into target/golden/now and compare with the baseline
#
# Four levels are compared, because the graph alone can hide a difference:
#   graphs    what `shape snapshot` and `shape diff` write (target/release/shape)
#   parsed    every source file as its reader describes it   (tests/golden_dump.rs)
#   snapshot  the classes and links assembled from them      (tests/golden_dump.rs)
#   mrs       what `shape mrs` writes: a graph per unmerged branch and index.json
#
# Inputs: the Java and Vue repository mirrored in repos/btlr.git (main, and each of its branches
# compared with main), and this project at a fixed commit (a snapshot and one comparison), so that
# the input does not move while the code is reorganised.
set -euo pipefail
cd "$(dirname "$0")/.."

mode="${1:-check}"
case "$mode" in baseline | check) ;; *) echo "usage: scripts/golden.sh baseline|check" >&2; exit 2 ;; esac
out="target/golden/$([ "$mode" = baseline ] && echo baseline || echo now)"
BTLR=repos/btlr.git
BTLR_BRANCHES="trial/architecture-marks epic-8-phase-4-frontend epic-8-phase-B epic-8"
SELF_REV=d235bad
SELF_BASE=36e247b

[ -d "$BTLR" ] || { echo "no $BTLR: run shape sync btlr first" >&2; exit 2; }
git cat-file -e "$SELF_REV^{commit}" || { echo "commit $SELF_REV is not in this repository" >&2; exit 2; }

echo "building..."
cargo build --release --quiet
cargo test --release --quiet --test golden_dump --no-run 2>/dev/null
shape=target/release/shape
rm -rf "$out"; mkdir -p "$out/graphs"

echo "graphs..."
"$shape" snapshot --repo "$BTLR" --rev main --source all --out "$out/graphs/btlr-main.json" > /dev/null
for b in $BTLR_BRANCHES; do
  "$shape" diff --repo "$BTLR" --base main --head "$b" --out "$out/graphs/btlr-${b//\//-}.json" > /dev/null
done
"$shape" snapshot --repo . --rev "$SELF_REV" --source all --out "$out/graphs/self.json" > /dev/null
"$shape" diff --repo . --base "$SELF_BASE" --head "$SELF_REV" --out "$out/graphs/self-diff.json" > /dev/null

echo "merge request list..."
"$shape" mrs --repo "$BTLR" --target main --no-github --out-dir "$out/mrs" > /dev/null

echo "parsed files and snapshots..."
dump() {  # dump <name> <repository> <commit>
  SHAPE_DUMP_REPO="$2" SHAPE_DUMP_REV="$3" SHAPE_DUMP_OUT="$out/$1" \
    cargo test --release --quiet --test golden_dump -- --ignored > /dev/null
}
dump btlr-main "$BTLR" main
for b in $BTLR_BRANCHES; do dump "btlr-${b//\//-}" "$BTLR" "$b"; done
dump self . "$SELF_REV"

( cd "$out" && find . -type f | sort | xargs sha256sum ) > "$out.sums"
echo "$(wc -l < "$out.sums") files in $out"
[ "$mode" = baseline ] && exit 0

if diff -q target/golden/baseline.sums "$out.sums" > /dev/null; then
  echo "SAME as the baseline"
else
  echo "DIFFERENT from the baseline:"
  diff target/golden/baseline.sums "$out.sums" | grep '^[<>]' | awk '{print $3}' | sort -u | sed 's/^/  /'
  echo "compare with: diff target/golden/baseline/<file> target/golden/now/<file>"
  exit 1
fi
