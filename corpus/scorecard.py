"""Phase 0 scorecard: is each local Unity export cheaper after compiling, and does it still look like Unity?

For every export in corpus/local/unity-glb/exports.txt this builds the import without compiler stages and the
compiled package, measures both with `civbb-client measure` (release, one worker), and scores the compiled package
against Unity's reference renders in corpus/local/unity-ref/<name>/ (ADR 0048). Prints one Markdown table, then a
second with CPU per avatar against Unity's at 1 and 40 copies, unoptimised (`unity`) and after AvatarOptimizer
(`aao`), from `corpus/unity_baseline.py`'s files in corpus/local/unity-baseline/<variant>/ (ADR 0081).

    cargo build --release -p civbb-pipeline -p civbb-client --bins
    python corpus/scorecard.py [name-filter] > scorecard.md

Run it alone: measuring while anything compiles gives meaningless numbers. Outputs go to corpus/local/scorecard/.
"""
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LOCAL = ROOT / "corpus" / "local"
BIN = ROOT / "target" / "release"
OUT = LOCAL / "scorecard"
KEY = LOCAL / "unity-ref" / "key"
PUBLIC_KEY = LOCAL / "unity-ref" / "key.pub"  # written by `civbb build`


def run(*args):
    """Runs a release binary and returns its stdout; raises with its stderr on failure."""
    cmd = [str(BIN / args[0]), *map(str, args[1:])]
    p = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8")
    if p.returncode != 0:
        raise RuntimeError(f"{' '.join(map(str, args))}: {p.stderr.strip()[-400:]}")
    return p.stdout


def measure_json(pkg, avatars=100):
    m = json.loads(run("civbb-client", "measure", pkg, "--key", PUBLIC_KEY, "--avatars", avatars))
    # `measure` pins its worker to a performance core (ADR 0080); unpinned numbers are core-class noise.
    if not m["cpu"].get("pinned"):
        raise RuntimeError(f"{pkg}: measure ran unpinned")
    return m


def measure(pkg):
    m = measure_json(pkg)
    gpu = m["gpu"]["gpu_ms_per_avatar"] * 1000 if m["gpu"] else float("nan")
    return m["cpu"]["ms_per_avatar"] * 1000, gpu


# Unity's animator markers (ADR 0081); the rest of `PlayerLoop` is mostly the SDK's managed dynamics.
ANIMATOR = ["Update.DirectorUpdate", "PreLateUpdate.DirectorUpdateAnimationBegin", "PreLateUpdate.DirectorUpdateAnimationEnd"]
COPIES = (1, 40)


def ours(pkg):
    """Our CPU µs per avatar, total and animator, at each of COPIES."""
    out = {}
    for n in COPIES:
        c = measure_json(pkg, n)["cpu"]
        out[n] = (c["ms_per_avatar"] * 1000, c["systems_ms_per_avatar"]["animator"] * 1000)
    return out


def unity(variant, name):
    """Unity's CPU µs per avatar, total (`PlayerLoop`) and animator, at each of COPIES, less the 0-copy frame."""
    f = LOCAL / "unity-baseline" / variant / f"{name}.json"
    if not f.exists():
        return None
    runs = {r["copies"]: r["marker_ms"] for r in json.loads(f.read_text(encoding="utf-8"))["runs"]}
    per = lambda n, keys: sum(runs[n][k] - runs[0][k] for k in keys) / n * 1000
    return {n: (per(n, ["PlayerLoop"]), per(n, ANIMATOR)) for n in COPIES}


def views_mean(state):
    return sum(v["mean"] for v in state["views"]) / len(state["views"])


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    flt = re.compile(sys.argv[1] if len(sys.argv) > 1 else ".")
    rows = []
    for line in (LOCAL / "unity-glb" / "exports.txt").read_text(encoding="utf-8").splitlines():
        name = line.split("|")[0].strip()
        if not name or not flt.search(name):
            continue
        d = OUT / name
        d.mkdir(parents=True, exist_ok=True)
        glb = LOCAL / "unity-glb" / f"{name}.glb"
        source, compiled, report = d / "source.civpkg", d / "compiled.civpkg", d / "report.json"
        run("civbb", "build", glb, "--key", KEY, "--unstaged", "-o", source)
        run("civbb", "build", glb, "--key", KEY, "-o", compiled, "--report", report)
        r = json.loads(report.read_text(encoding="utf-8"))
        first, last = r["stages"][0], r["stages"][-1]
        cpu0, gpu0 = measure(source)
        cpu1, gpu1 = measure(compiled)
        ref = LOCAL / "unity-ref" / name
        unity_rest = unity_worst = float("nan")
        current = "no reference"
        if (ref / "rig.json").exists():
            rig = run("civbb-client", "rig", source, "--key", PUBLIC_KEY)
            current = "yes" if json.loads(rig) == json.loads((ref / "rig.json").read_text(encoding="utf-8")) else "stale"
            p = json.loads(run("civbb-client", "parity", ref, compiled, "--key", PUBLIC_KEY))
            (d / "unity-parity.json").write_text(json.dumps(p, indent=1), encoding="utf-8")
            unity_rest = views_mean(p["states"][0])
            unity_worst = max(views_mean(s) for s in p["states"])
        rows.append((name, first, last, cpu0, cpu1, gpu0, gpu1, unity_rest, unity_worst, current,
                     ours(compiled), unity("unity", name), unity("aao", name)))
        print(f"{name}: done", file=sys.stderr)

    print("| export | draws | shapes | CPU µs/avatar | GPU µs/avatar | Unity FLIP rest | Unity FLIP worst | reference current |")
    print("| --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |")
    for name, a, b, cpu0, cpu1, gpu0, gpu1, rest, worst, cur, *_ in rows:
        print(
            f"| {name} | {a['draws']} → {b['draws']} | {a['blend_shapes']} → {b['blend_shapes']} "
            f"| {cpu0:.1f} → {cpu1:.1f} | {gpu0:.1f} → {gpu1:.1f} | {rest:.3f} | {worst:.3f} | {cur} |"
        )

    def cell(t, n, part):
        return f"{t[n][part]:.1f}" if t else "–"

    print("\nCPU µs per avatar at 1 / 40 copies, compiled against Unity (ADR 0081); total, then the animator alone.\n")
    print("| export | CIVBB | Unity | Unity + AAO | CIVBB animator | Unity animator | Unity + AAO animator |")
    print("| --- | ---: | ---: | ---: | ---: | ---: | ---: |")
    for name, *_, mine, u, aao in rows:
        cols = [" / ".join(cell(t, n, part) for n in COPIES) for part in (0, 1) for t in (mine, u, aao)]
        print(f"| {name} | {' | '.join(cols)} |")


if __name__ == "__main__":
    main()
