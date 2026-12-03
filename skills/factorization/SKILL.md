---
name: factorization
description: Implement and maintain repository-wide factorization analysis across programming languages. Use when asked to implement the factorization skill, annotate features and capabilities, or build static complexity metrics, configurable rankings, lint checks, CI integration, and AGENTS.md instructions in a codebase.
---

# Factorization

Read and follow the complete [Factorization procedure](vendor/SKILL.md) before
working. Load its referenced contracts and resources at the stages it specifies.
Resolve their paths relative to `vendor/SKILL.md`, not this entry point.

The complete supplied skill is preserved under `vendor/`: annotation and data
contracts, language adaptation, metric formulas, integration and validation
procedures, mathematical reference functions, numerical vectors, configuration
checklist, agent-instruction template, and interface assets. `UPSTREAM.json`
records the exact distribution hashes. Keep the distribution intact when moving
or installing this skill; importing a new version requires deliberate manifest
and conformance verification.

In a Nexus source checkout, first follow its `AGENTS.md`, feature specifications,
and existing analysis configuration. An explicit request to implement
Factorization authorizes the procedure's repository rollout; installing or
refreshing this skill only makes that procedure available. Reconcile existing
tooling and annotations when applying it rather than creating competing systems.

Run the portable reference checks from the supplied distribution directory:

```sh
cd PATH_TO_THIS_SKILL/vendor
python3 -B -m unittest discover -s scripts -p test_metric_kernel.py
python3 -B scripts/metric_kernel.py --check-vectors assets/metric-vectors.json
```

The standalone reference functions use Python's standard library. They may be
ported to the target codebase's normal toolchain using the numerical vectors.
Keep routine repository analysis deterministic and independent of the installing
agent or its personal skill directory.
