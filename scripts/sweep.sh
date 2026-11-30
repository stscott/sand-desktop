#!/usr/bin/env bash
# Run the offscreen visitor checks many times in parallel, to see how a check's result spreads
# (the GPU sand sim races, so runs differ slightly).
#
#   scripts/sweep.sh TAG RUNS MAXJOBS [validate args...]
#
# RUNS runs per style; STYLES="dali smooth" sweeps those visitor styles (unset: the default).
# Extra args go to validate after `--only visit-` (a second `--only` narrows it). Output goes
# to debug/sweep/TAG/STYLE/: `results` (one line per run), the stdout of passing runs, and the
# whole output (frames, report, stderr) of every failing run as fail-N/.
#
# Environment: SAND_ADAPTER (GPU name substring, default 3080), EXE (binary, default
# target/release/sand-desktop; copy it elsewhere to keep building while a sweep runs),
# MINFREE (MiB of free GPU memory needed before starting a run, default 450). A run that
# can't create its GPU device (memory taken by other work) is retried, not counted.
set -u
cd "$(dirname "$(readlink -f "$0")")/.."
tag=$1 runs=$2 maxjobs=$3
shift 3
exe=${EXE:-$PWD/target/release/sand-desktop}
export SAND_ADAPTER=${SAND_ADAPTER:-3080}
minfree=${MINFREE:-450}
gpu=$(nvidia-smi --query-gpu=index,name --format=csv,noheader 2>/dev/null | grep -i "$SAND_ADAPTER" | head -1 | cut -d, -f1)
free_mb() {
  if [[ -n $gpu ]]; then nvidia-smi --query-gpu=memory.free --format=csv,noheader,nounits -i "$gpu"; else echo 999999; fi
}
root=debug/sweep/$tag

one() {
  local base=$1 i=$2
  shift 2
  local d=$base/run-$i tries=0 rc
  while :; do
    rm -rf "$d"
    mkdir -p "$d"
    "$exe" validate --only visit- --out "$d/out" "$@" >"$d/stdout" 2>"$d/stderr"
    rc=$?
    if ((rc != 0)) && grep -q "request_device" "$d/stderr"; then
      tries=$((tries + 1))
      echo "$base run $i: no GPU device, retry $tries" >>"$root/retries.log"
      sleep $((5 + RANDOM % 10))
      continue
    fi
    if ((rc == 0)); then
      mv "$d/stdout" "$base/pass-$i.stdout"
      rm -rf "$d"
      echo "$i PASS" >>"$base/results"
    else
      mv "$d" "$base/fail-$i"
      echo "$i FAIL rc=$rc $(grep -h '^FAIL' "$base/fail-$i/stdout" | cut -d: -f1 | tr '\n' ';')" >>"$base/results"
    fi
    return
  done
}

mkdir -p "$root"
for i in $(seq 1 "$runs"); do
  for s in ${STYLES:-default}; do
    base=$root/$s
    mkdir -p "$base"
    args=("$@")
    [[ $s != default ]] && args+=(--style "$s")
    while (($(jobs -rp | wc -l) >= maxjobs)) || (($(free_mb) < minfree)); do sleep 2; done
    one "$base" "$i" "${args[@]}" &
    sleep 1
  done
done
wait
for r in "$root"/*/results; do
  echo "$(basename "$(dirname "$r")"): $(grep -c PASS "$r") pass, $(grep -c FAIL "$r") fail $(grep FAIL "$r" | cut -d' ' -f4- | sort | uniq -c | tr '\n' ' ')"
done
echo "device retries: $(cat "$root/retries.log" 2>/dev/null | wc -l)"
