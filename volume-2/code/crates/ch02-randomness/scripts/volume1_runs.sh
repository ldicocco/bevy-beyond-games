#!/bin/sh
# Runs Volume 1's twin (the `twin-headless` binary of Volume 1, Chapter 27) once
# per seed and prints the hourly KPI rows of every run as one CSV table, with
# the seed in the first column. `ch02_compare_twins` reads that table, so no
# Volume 2 crate links Volume 1's code.
#
# Usage (from volume-2/code):
#   sh crates/ch02-randomness/scripts/volume1_runs.sh HOURS FIRST-LAST [FIRST-LAST ...] \
#     > crates/ch02-randomness/assets/volume1_twin_runs.csv
set -eu

hours=$1
shift
here=$(cd "$(dirname "$0")/.." && pwd)
volume1=$(cd "$here/../../../../volume-1/code" && pwd)

# Volume 1 has its own workspace and target directory.
(cd "$volume1" && cargo build --quiet -p twin-app --bin twin-headless)
binary="$volume1/target/debug/twin-headless"
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT

# Volume 1 writes: hour,good_in_hour,scrapped_in_hour,wip,throughput_per_hour,
# avg_lead_time_min,line_oee. Keep the columns the comparison uses.
echo "seed,hour,good_in_hour,scrapped_in_hour,wip,avg_lead_time_min"
for range in "$@"; do
    first=${range%-*}
    last=${range#*-}
    for seed in $(seq "$first" "$last"); do
        "$binary" --seed "$seed" --hours "$hours" --csv "$scratch/run.csv" > /dev/null
        tail -n +2 "$scratch/run.csv" |
            awk -F, -v seed="$seed" '{ print seed "," $1 "," $2 "," $3 "," $4 "," $6 }'
    done
done
