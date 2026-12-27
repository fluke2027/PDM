# usage: ./run-tests.sh [release]   builds, then runs the engine and window tests side by side, printing only problems and totals
cd "$(dirname "$0")" && . ./env.sh; mkdir -p target
cargo test --no-run --tests ${1:+--$1} > target/build.log 2>&1 || { grep -E '^(error|warning)|-->|^ *[0-9]+ \| ' target/build.log | cut -c1-260 | head -60; exit 1; }
get() { sed -nE "s/.*Executable .*$1\.rs \((.*\.exe)\).*/\1/p" target/build.log | tail -1 | tr '\\' '/'; }
(timeout 60 "./$(get engine)" > target/engine.log 2>&1; echo "exit $?" >> target/engine.log) & (timeout 60 "./$(get ui)" target/shots > target/ui.log 2>&1; echo "exit $?" >> target/ui.log) & (timeout 60 "./$(get modern)" target/shots > target/modern.log 2>&1; echo "exit $?" >> target/modern.log) & wait
for t in engine ui modern; do echo "== $t: $(grep -c '^ok' target/$t.log) ok"; grep -vE '^ok' target/$t.log | cut -c1-400 | head -25; done
