# Automatic inlining (draft)

Treat hierarchy flattening separately; preserve sequential behavior, latency, clock/reset and interface semantics.

Acceptance: audit existing passes, compare optimized and baseline behavior, require structural evidence, preserve observable effects, reject unsupported cases, bound optimization growth. Coordinate with atto-spec #625 and atto-platform-conformance #1747. No implementation or tests claimed.
