# core

`cmp.atto`, `perf_policy.atto` and `slice.atto` are pinned copies from
[atto-common-source](https://github.com/atto-lang/atto-common-source). Change them
there; `vendor/atto-stdlib/lock.json` names the version. Each has a guest program
there, under `tests/fixtures/guests`, which calls its functions and checks the limits.

* `slice`: works on a range of an `Array<int>` that the caller owns: reading, searching,
  comparing, and checking the order. A wrong range gives `None` or `false`.
* `cmp`: orders two or three `int` values.
* `perf_policy`: decides when to record a measurement.

The shared `iter` takes functions as arguments, which this compiler does not support, so it
is not here. None of these files allocates. There is no general `Slice<T>`, `Iterator<T>` or `Ordering` yet.
