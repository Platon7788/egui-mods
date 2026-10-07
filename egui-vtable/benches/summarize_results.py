"""Парный разбор валидированных CSV; noise rule — эвристика, не significance test.

python egui-vtable/benches/summarize_results.py --stem .git/vtable-vtree-stream-final
python egui-vtable/benches/summarize_results.py --stem .git/vtable-vtree-bench-final --ordinary --format markdown
"""
from __future__ import annotations

import argparse
import csv
import json
import math
import re
import statistics
from collections import defaultdict
from pathlib import Path


# Канонический inventory соответствует standalone quality_bench.rs --list.
ORDINARY_SCENES = frozenset(
    f"{focus}-{domain}-{kind}"
    for focus in ("focused", "unfocused")
    for domain in ("table", "tree")
    for kind in ("short", "long", "filtered-sort")
)


def require(condition: bool, message: str) -> None:
    if not condition:
        raise ValueError(message)


def number(value: str, *, positive: bool = False) -> float:
    result = float(value)
    require(math.isfinite(result), f"nonfinite value: {value!r}")
    require(result > 0 if positive else result >= 0, f"invalid value: {value!r}")
    return result


def nearest_rank(values: list[float], q: float) -> float:
    require(bool(values), "empty quantile input")
    ordered = sorted(values)
    return ordered[max(0, math.ceil(q * len(ordered)) - 1)]


def hashes(value: object) -> dict[str, str]:
    require(isinstance(value, dict) and bool(value), "missing source hash inventory")
    require(all(isinstance(k, str) and isinstance(v, str)
                and re.fullmatch(r"[0-9a-fA-F]{64}", v) for k, v in value.items()),
            "malformed source hash inventory")
    return {k: v.lower() for k, v in value.items()}


def metadata(stem: Path, ordinary: bool) -> dict:
    data = json.loads(Path(f"{stem}-metadata.json").read_text(encoding="utf-8-sig"))
    require(isinstance(data, dict), "metadata must be an object")
    flag = "valid_without_observed_compilation" if ordinary else "valid"
    require(data.get(flag) is True, f"metadata rejects run: {flag}")
    require(data.get("source_stable") is True, "source_stable is not true")
    initial = hashes(data.get("source_initial_sha256"))
    final = hashes(data.get("source_sha256" if ordinary else "source_final_sha256"))
    require(initial == final, "initial/final source hashes differ")
    require(isinstance(data.get("exe_sha256"), str)
            and re.fullmatch(r"[0-9a-fA-F]{64}", data["exe_sha256"]), "missing exe hash")
    if not ordinary:
        require(data.get("exe_stable") is True, "exe_stable is not true")
    if ordinary and "exe_stable" in data:
        require(data["exe_stable"] is True, "ordinary exe changed")
    # Старые ordinary artifacts могли фиксировать только конечный hash;
    # новые runner дополнительно проверяют неизменность бинарника.
    require(data.get("repetitions") == (12 if ordinary else 8), "unexpected repetitions")
    require(data.get("cpu_frames_per_arm") in ((200, 1000) if ordinary else (16,)), "unexpected CPU frame budget")
    require(data.get("allocator_frames_per_arm", data.get("allocation_frames_per_arm"))
            == (50 if ordinary else 4), "unexpected allocation frame budget")
    stages = data.get("stages")
    require(isinstance(stages, list) and len(stages) == 2, "missing control/paired stages")
    require(all(isinstance(s, dict) for s in stages), "malformed stage record")
    require({s.get("mode") for s in stages} == {"control", "paired"}, "wrong stage modes")
    require(not data.get("preflight"), "observed preflight compiler activity")
    for stage in stages:
        require(stage.get("exit") == 0 and stage.get("rows_valid") is True,
                f"invalid stage: {stage.get('mode')}")
        require(not stage.get("workers"), "observed stage compiler activity")
    return data


def load_csv(path: Path) -> list[dict[str, str]]:
    with path.open(encoding="utf-8-sig", newline="") as handle:
        rows = list(csv.DictReader(handle))
    require(bool(rows), f"empty CSV: {path}")
    return rows


def samples(rows: list[dict[str, str]], data: dict, ordinary: bool) -> dict:
    """Независимо проверяем уникальность/coverage, не доверяя summary CSV."""
    groups = defaultdict(lambda: defaultdict(lambda: defaultdict(dict)))
    seen = set()
    repetitions = data["repetitions"]
    for row in rows:
        scene = row["scene"]
        require(bool(scene), "empty scene")
        rep, order = int(row["rep"]), int(row["order"])
        require(0 <= rep < repetitions, "rep outside declared range")
        arm = row["version"] if ordinary else row["arm"]
        baseline, candidate = ("old", "current") if ordinary else ("baseline", "candidate")
        require(arm in (baseline, candidate), "unknown arm")
        expected_order = 0 if (rep % 2 == 0) == (arm == baseline) else 1
        require(order == expected_order, "AB/BA order mismatch")
        if ordinary:
            identity = (scene, rep, arm)
            require(identity not in seen, "duplicate ordinary observation")
            groups[scene][rep][arm] = {
                "cpu": [number(row["ns_frame"], positive=True)],
                "calls": [number(row["alloc_calls_frame"])],
                "bytes": [number(row["requested_bytes_frame"])],
            }
        else:
            kind, frame = row["kind"], int(row["frame"])
            require(kind in ("cpu", "allocation"), "unknown sample kind")
            count = data["cpu_frames_per_arm"] if kind == "cpu" else data["allocation_frames_per_arm"]
            require(0 <= frame < count, "frame outside declared range")
            identity = (scene, rep, arm, kind, frame)
            require(identity not in seen, "duplicate individual observation")
            ns = number(row["ns"], positive=kind == "cpu")
            calls, size = number(row["alloc_calls"]), number(row["requested_bytes"])
            if kind == "cpu":
                require(calls == size == 0, "CPU row includes allocation observations")
            else:
                require(ns == 0, "allocation row includes CPU timing")
            target = groups[scene][rep][arm]
            target.setdefault(kind, {})[frame] = (ns, calls, size)
        seen.add(identity)
    scenes = set(groups)
    if not ordinary:
        declared = data.get("scenes")
        require(isinstance(declared, list) and len(declared) == len(set(declared))
                and scenes == set(declared), "scene inventory differs from metadata")
    else:
        if "scenes" not in data and "scene_inventory" not in data:
            # Старый формат публиковал только полный ordinary прогон.
            require(len(scenes) == 12, "ordinary runner requires twelve scenes")
        else:
            inventory, declared = data.get("scene_inventory"), data.get("scenes")
            require(isinstance(inventory, list)
                    and all(isinstance(name, str) for name in inventory),
                    "ordinary scene_inventory must be a string array")
            require(len(inventory) == 12 and len(set(inventory)) == 12
                    and set(inventory) == ORDINARY_SCENES,
                    "ordinary scene_inventory must contain twelve unique known scenes")
            require(isinstance(declared, list) and bool(declared)
                    and all(isinstance(name, str) for name in declared),
                    "ordinary scenes must be a nonempty string array")
            require(len(declared) == len(set(declared))
                    and set(declared).issubset(ORDINARY_SCENES),
                    "ordinary declared scenes contain duplicate or unknown IDs")
            require(scenes == set(declared),
                    "ordinary CSV scenes differ from declared subset")
    for scene, reps in groups.items():
        require(set(reps) == set(range(repetitions)), f"missing reps: {scene}")
        for arms in reps.values():
            require(set(arms) == {baseline, candidate}, f"missing arm: {scene}")
            if not ordinary:
                for arm, part in arms.items():
                    require(set(part) == {"cpu", "allocation"}, "missing sample kind")
                    require(set(part["cpu"]) == set(range(data["cpu_frames_per_arm"])), "missing CPU frame")
                    require(set(part["allocation"]) == set(range(data["allocation_frames_per_arm"])), "missing allocation frame")
                    cpu = part["cpu"]
                    allocation = part["allocation"]
                    arms[arm] = {
                        "cpu": [cpu[i][0] for i in sorted(cpu)],
                        "calls": [allocation[i][1] for i in sorted(allocation)],
                        "bytes": [allocation[i][2] for i in sorted(allocation)],
                    }
    return groups


def ratio(numerator: float, denominator: float) -> float | None:
    # Нельзя выдавать infinity/0/0 за измеренный finite ratio.
    return numerator / denominator if denominator > 0 else None


def arm_summary(reps: dict, arm: str, ordinary: bool) -> dict:
    cpu = [v for pair in reps.values() for v in pair[arm]["cpu"]]
    calls = [v for pair in reps.values() for v in pair[arm]["calls"]]
    size = [v for pair in reps.values() for v in pair[arm]["bytes"]]
    result = {"cpu_observations": len(cpu), "mean_ns": statistics.mean(cpu),
              "mean_alloc_calls_frame": statistics.mean(calls),
              "mean_requested_bytes_frame": statistics.mean(size)}
    if not ordinary:
        result["observed_worst_frame_ns"] = max(cpu)
        result["individual_frame_quantiles_ns"] = {
            f"p{int(q * 100)}": nearest_rank(cpu, q) for q in (.50, .95, .99)
        }
    # Ordinary observations уже усреднены внутри CPU batch; tail из них не выводим.
    return result


def paired_ratios(reps: dict, baseline: str, candidate: str) -> list[float]:
    return [statistics.mean(reps[r][candidate]["cpu"])
            / statistics.mean(reps[r][baseline]["cpu"]) for r in sorted(reps)]


def memory_rows(path: Path) -> list[dict]:
    rows = load_csv(path)
    result, seen = [], set()
    fields = ("seed_live_bytes", "steady_live_bytes", "observed_frame_peak_bytes", "after_drop_delta")
    for row in rows:
        key = row["scene"], row["arm"]
        require(key not in seen and key[1] in ("baseline", "candidate"), "invalid/duplicate memory arm")
        seen.add(key)
        values = {field: int(row[field]) for field in fields}
        require(all(values[f] >= 0 for f in fields[:3]), "negative live bytes")
        require(values[fields[2]] >= max(values[fields[0]], values[fields[1]]), "invalid quiescent peak")
        result.append({"scene": key[0], "arm": key[1], **values})
    for scene, _ in seen:
        require((scene, "baseline") in seen and (scene, "candidate") in seen, "missing memory arm")
    return result


def summarize(stem: Path, ordinary: bool, memory: Path | None = None) -> dict:
    data = metadata(stem, ordinary)
    control = samples(load_csv(Path(f"{stem}-control.csv")), data, ordinary)
    paired = samples(load_csv(Path(f"{stem}-paired.csv")), data, ordinary)
    require(set(control) == set(paired), "control/paired scene mismatch")
    baseline, candidate = ("old", "current") if ordinary else ("baseline", "candidate")
    scenes = []
    for scene in sorted(paired):
        current_ratios = paired_ratios(paired[scene], baseline, candidate)
        control_ratios = paired_ratios(control[scene], baseline, candidate)
        median = statistics.median(current_ratios)
        noise = nearest_rank([abs(r - 1.0) for r in control_ratios], .95)
        # Заранее выбранная консервативная конвенция: не доверительный интервал.
        lower, upper = median * max(0.0, 1.0 - noise), median * (1.0 + noise)
        verdict = "win_outside_control_noise" if upper < 1.0 else (
            "regression_outside_control_noise" if lower > 1.0 else "unresolved_within_control_noise")
        b = arm_summary(paired[scene], baseline, ordinary)
        c = arm_summary(paired[scene], candidate, ordinary)
        scenes.append({"scene": scene, "baseline": b, "candidate": c,
                       "paired_cpu_ratio_by_rep": current_ratios,
                       "median_paired_cpu_ratio": median,
                       "control_cpu_ratio_by_rep": control_ratios,
                       "control_abs_ratio_deviation_p95": noise,
                       "heuristic_ratio_bounds": {"lower": lower, "upper": upper},
                       "verdict": verdict,
                       "allocation_call_ratio_of_means": ratio(c["mean_alloc_calls_frame"], b["mean_alloc_calls_frame"]),
                       "requested_byte_ratio_of_means": ratio(c["mean_requested_bytes_frame"], b["mean_requested_bytes_frame"])})
    output = {"stem": str(stem), "ordinary": ordinary, "exe_sha256": data["exe_sha256"],
              "repetitions": data["repetitions"], "scenes": scenes,
              "method": "CPU ratio = candidate/baseline per repetition mean; report median of paired ratios. Control noise = nearest-rank p95(abs(control ratio - 1)). Bounds = median ratio * (1 +/- noise), lower clamped at 0. A win requires upper < 1; regression requires lower > 1; otherwise unresolved. Heuristic, NOT confidence interval/significance test.",
              "limits": ["ordinary CPU values are repetition averages, not individual-frame tails" if ordinary else "stream quantiles pool individual frames across repetitions; not independent-trial significance estimates",
                         "gross requested allocation traffic is not retained heap/RSS",
                         "metadata validity is checked; finite compiler observation cannot exclude every transient competing workload",
                         "no achieved rows/s, global FPS or universal performance conclusion",
                         ("ordinary metadata certifies initial/final binary stability" if data.get("exe_stable") is True else "historical ordinary metadata records only the final binary hash") if ordinary else "stream metadata explicitly certifies initial/final binary stability"]}
    if memory:
        output["auxiliary_memory"] = {"path": str(memory), "provenance_validated": False,
                                      "rows": memory_rows(memory),
                                      "limits": "Separate memory CSV has no linked runner metadata here: caller must verify its binary/source provenance. Net live requested-block deltas and quiescent observed peak, NOT transient peak/RSS/object-level release proof. Never mixed into CPU/traffic ratios."}
    return output


def markdown(data: dict) -> str:
    out = ["# Парный разбор benchmark", "", data["method"], "",
           "Ratio < 1 означает меньшую CPU стоимость candidate. Verdict — консервативная конвенция по control, не статистическая значимость.", "",
           "| Scene | Median CPU ratio | Control noise p95 | Verdict | Bytes ratio |", "|---|---:|---:|---|---:|"]
    for scene in data["scenes"]:
        byte_ratio = scene["requested_byte_ratio_of_means"]
        out.append(f"| {scene['scene'].replace('|', '/')} | {scene['median_paired_cpu_ratio']:.6f} | {scene['control_abs_ratio_deviation_p95']:.6f} | {scene['verdict']} | {byte_ratio:.6f} |" if byte_ratio is not None else
                   f"| {scene['scene'].replace('|', '/')} | {scene['median_paired_cpu_ratio']:.6f} | {scene['control_abs_ratio_deviation_p95']:.6f} | {scene['verdict']} | n/a (zero baseline) |")
    out.extend(["", "CPU значения (ns):", "",
                "| Scene | Baseline mean | Candidate mean | Baseline p50/p95/p99 | Candidate p50/p95/p99 |",
                "|---|---:|---:|---|---|"])
    for scene in data["scenes"]:
        def tails(arm: dict) -> str:
            if "individual_frame_quantiles_ns" not in arm:
                return "n/a (repetition means)"
            q = arm["individual_frame_quantiles_ns"]
            return "/".join(f"{q[k]:.1f}" for k in ("p50", "p95", "p99"))
        b, c = scene["baseline"], scene["candidate"]
        out.append(f"| {scene['scene'].replace('|', '/')} | {b['mean_ns']:.1f} | {c['mean_ns']:.1f} | {tails(b)} | {tails(c)} |")
    out.extend(["", "Allocation traffic (среднее на кадр, отдельные проходы):", "",
                "| Scene | Calls baseline/candidate | Calls ratio | Requested bytes baseline/candidate | Bytes ratio |",
                "|---|---:|---:|---:|---:|"])
    for scene in data["scenes"]:
        b, c = scene["baseline"], scene["candidate"]
        calls = scene["allocation_call_ratio_of_means"]
        size = scene["requested_byte_ratio_of_means"]
        calls_text = f"{calls:.6f}" if calls is not None else "n/a (zero baseline)"
        size_text = f"{size:.6f}" if size is not None else "n/a (zero baseline)"
        out.append(f"| {scene['scene'].replace('|', '/')} | {b['mean_alloc_calls_frame']:.1f}/{c['mean_alloc_calls_frame']:.1f} | {calls_text} | {b['mean_requested_bytes_frame']:.1f}/{c['mean_requested_bytes_frame']:.1f} | {size_text} |")
    out.extend(["", "Ограничения:", ""] + [f"- {limit}" for limit in data["limits"]])
    if "auxiliary_memory" in data:
        out.extend(["", "Auxiliary memory: provenance НЕ подтвержден этим helper; смотрите отдельные данные/ограничения в JSON."])
        out.extend(["", "| Scene | Arm | Seed live bytes | Steady live bytes | Observed quiescent peak | After-Drop net delta |",
                    "|---|---|---:|---:|---:|---:|"])
        for row in data["auxiliary_memory"]["rows"]:
            out.append(f"| {row['scene'].replace('|', '/')} | {row['arm']} | {row['seed_live_bytes']} | {row['steady_live_bytes']} | {row['observed_frame_peak_bytes']} | {row['after_drop_delta']} |")
    return "\n".join(out) + "\n"


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--stem", type=Path, required=True)
    parser.add_argument("--ordinary", action="store_true", help="old/current ordinary schema (12 reps)")
    parser.add_argument("--format", choices=("json", "markdown"), default="json")
    parser.add_argument("--memory-csv", type=Path)
    args = parser.parse_args()
    try:
        data = summarize(args.stem, args.ordinary, args.memory_csv)
        print(json.dumps(data, ensure_ascii=False, indent=2, allow_nan=False) if args.format == "json" else markdown(data), end="\n" if args.format == "json" else "")
    except (ValueError, KeyError, TypeError, OSError) as error:
        parser.exit(2, f"Invalid measurement artifacts: {error}\n")


if __name__ == "__main__":
    main()
