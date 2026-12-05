# Cleanup reference model scope

These byte-identical shared abstract models align HDL with the other eight compiler repositories for reference arithmetic and receipt protocol review. They assume serialized transitions, trusted receipts and eventual callback settlement for progress. They are not HDL RTL, hardware scheduling, synthesis, timing, or gate-level proofs. HDL target applicability and actual hardware refinement remain NOT_EXECUTED; no guest or hardware conformance cell is promoted.

The models are sourced from atto-source.llvm commit bcef9fd7cf28def2e4d3537bfd6ce9055396e023; model identities 605805a7a4fd8aeaf12745df7eb4b7a6a19c8ca2 and 813981e269a03351ad90f0dda439e600ac24f922.
