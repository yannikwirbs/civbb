#!/bin/sh
# What the script compiler lacks for each project in corpus/local/udonsharp: its errors by cause, most frequent first.
#   tools/script-lacks.sh [project] [causes]     all projects, 15 causes each; the projects run side by side
# UDONSHARP names another directory of the projects, as a worktree has none of its own.
# An unknown type hides the members used of it, so a cause that is gone can show new ones.
cd "$(dirname "$0")/.." || exit 1
corpus=${UDONSHARP:-corpus/local/udonsharp}
out=scratch/script-lacks
dll=tools/script-compiler/bin/Debug/net6.0/script-compiler.dll
dotnet build tools/script-compiler -v q >/dev/null || { echo "the compiler does not build"; exit 1; }
mkdir -p "$out"
echo '{"scripts":[]}' >"$out/world.json"

one() {
    find "$corpus/$1" -name '*.cs' -not -ipath '*/editor/*' >"$out/$1.files"
    [ -s "$out/$1.files" ] || return
    # as arguments, NUL separated: some paths have spaces
    if tr '\n' '\0' <"$out/$1.files" | xargs -0 sh -c 'dll=$0; w=$1; o=$2; shift 2; dotnet "$dll" "$w" "$@" -o "$o"' \
        "$dll" "$out/world.json" "$out/$1.wasm" 2>"$out/$1.err"; then
        echo "$1: compiles" >"$out/$1.txt"
        return
    fi
    sed -E 's/^.*\([0-9]+,[0-9]+\): error: //; s/ \(are you missing.*//; s/ and no accessible.*//' "$out/$1.err" |
        sort | uniq -c | sort -rn >"$out/$1.causes"
    {
        echo "$1: $(wc -l <"$out/$1.err") errors, $(wc -l <"$out/$1.causes") causes"
        head -n "$2" "$out/$1.causes"
    } >"$out/$1.txt"
}

for p in ${1:-$(ls "$corpus")}; do
    rm -f "$out/$p.txt"
    one "$p" "${2:-15}" &
done
wait
for p in ${1:-$(ls "$corpus")}; do [ -f "$out/$p.txt" ] && cat "$out/$p.txt"; done
exit 0
