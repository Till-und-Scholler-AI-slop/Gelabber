#!/bin/bash
# usage: tools/stale-objects.sh EMPTY_DIR [VERSION] : which commands link old code after two calls or two constants
# change places (anomalyco/blood#2519). Exit 0 = none does any more, so BLOOD_QUERY_V2_COLD can go from build.sh.
set -u; export BLOOD_JOBS=4
ver=${2:-0.0.21}; bad=0; top=${1:?}; mkdir -p "$top"; cd "$top" || exit 1
body() { case $1 in
 calls) echo "    let a = $2(n)
    $3(a)";;
 consts) [ $2 = dbl ] && echo "    ONE[n % 4] * 10 + TWO[n % 4]" || echo "    TWO[n % 4] * 10 + ONE[n % 4]";;
esac; }
write() { cat > src/main.blood <<B
namespace swap
priv const ONE: [u64; 4] = [1, 1, 1, 1]
priv const TWO: [u64; 4] = [2, 2, 2, 2]
@inline(never)
pub fn dbl(x: u64) -> u64 { x * 2 }
@inline(never)
pub fn inc(x: u64) -> u64 { x + 5 }
@inline(never)
pub fn both(n: u64) -> u64 {
$(body $1 $2 $3)
}
pub fn main() -> u8 needs { std.sys.Env } { both(std.os.args().len() + 3).to_u8() }
B
}
for what in calls consts; do
  [ $what = calls ] && { old=11; new=16; } || { old=12; new=21; }
  for verb in "build --dev" "build" "test" "test --dev" "test --release" "test --engine vm"; do
    d=$(echo "$what $verb" | tr ' ' '_'); mkdir -p $d/src; pushd $d >/dev/null
    echo 'Package { name: "swap", entry: "swap.main", toolchain: "'"$ver"'" }' > package.blood
    printf 'namespace swap\ntest "old order" { assert both(3) == %s }\n' $old > src/main_tests.blood
    write $what dbl inc
    case $verb in build*) blood $verb -o app >/dev/null; ./app; r1=$?;; *) blood $verb >/dev/null 2>&1; r1=$?;; esac
    write $what inc dbl
    case $verb in build*) blood $verb -o app >/dev/null; ./app; r2=$?; [ $r2 = $new ] && ok=ok || ok="WRONG (want $new)";;
      *) blood $verb >/dev/null 2>&1; r2=$?; [ $r2 != 0 ] && ok="ok (test fails, as it must)" || ok="WRONG: test still passes";; esac
    printf '%-8s %-20s first %-3s after the swap %-3s %s\n' "$what" "$verb" $r1 $r2 "$ok"; case $ok in WRONG*) bad=1;; esac; popd >/dev/null
  done
done
exit $bad
