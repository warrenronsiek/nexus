# Annotation and intermediate representation contract

Use this contract to define the repository's annotation specification, annotation resolver, source index, and machine-readable analysis schema. Persist the repository's chosen details in versioned configuration. Extend the contract for a language without changing the meaning of an existing field.

## Contents

- [1. Inventory and ownership](#1-inventory-and-ownership)
- [2. Annotation namespaces](#2-annotation-namespaces)
- [3. Resolution and provenance](#3-resolution-and-provenance)
- [4. Persistent identities](#4-persistent-identities)
- [5. Neutral analysis representation](#5-neutral-analysis-representation)
- [6. Scope and attribution](#6-scope-and-attribution)
- [7. Coverage and validity](#7-coverage-and-validity)

## 1. Inventory and ownership

Inventory the entire repository before selecting the implementation subset. Include first-party production code, tests, scripts, build logic, database schemas and migrations, infrastructure definitions, templates, and configuration that determines application behavior. Record documentation and data-only assets separately. Identify generated code, vendored dependencies, build products, binary files, and external submodules explicitly; attach a reason and originating rule to each exclusion. Do not treat an unrecognized extension as evidence that a file is irrelevant.

Include eligible untracked working files as well as tracked files; otherwise newly added code can evade the analyzer until committed. Use version-control ignore rules as evidence for build-output exclusions, not as permission to hide first-party code that policy includes. Bound discovery to declared repository roots. Record symlinks and external submodule boundaries without implicitly traversing outside those roots.

Choose an annotation unit for each language: usually a named callable, type or module declaration, executable top-level region, declarative resource, or schema object. Represent anonymous functions and closures when the parser gives them stable identities; otherwise attribute their source and control flow to the enclosing unit under a documented policy. Annotating every statement is unnecessary. Every relevant source region must, however, resolve to a classified unit or a visible unresolved inventory item.

Partition physical source into **owned regions**. A class does not own its methods' bodies a second time. An outer function either excludes a separately indexed closure or owns the closure under the selected policy. An embedded SQL region or template expression has one physical owner even when several adapters analyze it. Keep aggregate container size separate from a unit's owned size.

Require every counted source token or AST element to belong to exactly one mass-bearing atomic unit. A parent declaration may own only its exclusive residual region or be a non-mass container. Its inclusive total is a derived view over descendants and residual source, never another additive mass contribution. Validate conservation for each selected mass policy.

Choose one default source-mass policy, such as language-aware lexical tokens excluding comments, whitespace, and factorization annotations. Specify token treatment and language strata. Semantic AST node counts may be a second mass policy, but different parsers' AST counts are not interchangeable merely because both fields are called `nodes`. Store each policy's identifier and version. Compare unlike languages only under an explicitly selected common mass policy or a documented normalization.

Keep the corpus class separate from responsibility labels:

| Corpus class | Typical contents | Default reporting view |
| --- | --- | --- |
| `production` | Application and library implementation | Production complexity |
| `test` | Tests, fixtures, test helpers | Test complexity and coverage support |
| `tooling` | Build and repository automation, including the analyzer | Tooling complexity |
| `schema` | Tables, migrations, declarative data definitions | State/schema structure |
| `configuration` | Runtime, infrastructure, and behavioral configuration | Configuration structure |

Produce both separate corpus views and an explicit all-first-party view. Never improve a production score by silently moving the same code to an excluded corpus class.

## 2. Annotation namespaces

Create a registry with stable identifiers, concise definitions, parent relationships where applicable, and optional aliases for renamed identifiers. Select identifiers from behavior and responsibilities visible in existing code. An agent may infer the initial registry and annotations; subsequent analyzer runs must resolve stored annotations without an LLM or network service.

| Namespace or relation | Meaning | Examples |
| --- | --- | --- |
| `features` | Direct implementation of a product or domain feature | `inventory.reserve`, `billing.invoice` |
| `capabilities` | Direct implementation of a reusable technical mechanism | `time.parse`, `http.retry`, `factorization.analyze` |
| `roles` | Architectural function of a code unit | `domain`, `orchestrator`, `adapter`, `library`, `entrypoint` |
| `tests_features` | Test support or verification for a feature | `inventory.reserve` |
| `systems` | Optional logical system membership | `checkout-service`, `admin-client` |
| `resources` | Logical identities for state objects | `db.orders`, `db.orders.status`, `cache.session` |

Keep these namespaces separate in storage and metric parameters. Do not add capability identifiers to feature sets to make feature coverage appear complete. Do not assign every consuming feature to a shared date parser: annotate its parsing capability and derive its consumers through the selected dependency graph. A test's `tests_features` relation does not make the test part of a feature's production implementation.

Allow multiple feature or capability memberships when a unit directly implements several responsibilities. Permit a classified utility to have an empty feature set and a nonempty capability set. A role alone does not normally identify responsibility; document any role-only exception. An explicit unknown classification is neither a shared capability nor a feature named `unknown`.

Model resource identity independently of feature ownership. A table can support several features. Tag a schema declaration according to the chosen responsibility policy, and represent each callable's read/write access as an edge. Sharing a database connection or DAO type does not automatically imply access to the same logical state. Table, column, entity, aggregate, and DAO views may coexist, but record their different granularity.

Treat hierarchical identifiers as a taxonomy. Selecting a parent feature may include descendants. For similarity, choose an explicit resolution operation, such as mapping leaf labels to their ancestor at depth two. Do not append all ancestors to every set and then count shared roots as independent evidence of cohesion. Deduplicate labels after projection. Prohibit cyclic parent relationships and ambiguous aliases.

Use a single-parent hierarchy by default. If the repository requires a taxonomy graph with multiple parents, define selection and projection rules explicitly; one ambiguous choice of ancestor must not silently determine similarity or allocation.

## 3. Resolution and provenance

Support native annotations, structured comments, or a sidecar symbol manifest. Prefer the form that avoids runtime behavior changes and fits the language's tools. A sidecar is a real annotation mechanism when the resolver binds it to source identities, lints missing and stale bindings, and makes effective labels inspectable. Avoid introducing decorators, attributes, imports, reflection changes, or generated code solely for tagging unless their behavior-neutrality is established.

Designate one authoritative annotation source or an explicit conflict policy. Do not silently let whichever file is read last win. Normalize all supported syntax to the same operations:

| Operation per namespace | Resolution rule |
| --- | --- |
| Field absent | Inherit the nearest applicable lexical default |
| `set: [...]` | Replace the inherited set with the listed identifiers |
| `add: [...]` | Union the listed identifiers with the inherited set |
| `remove: [...]` | Remove identifiers from the inherited set |
| `clear: true` | Produce an intentionally empty set |

Forbid `set` with `add`, `remove`, or `clear` in one directive. Require `clear` to be boolean; `clear: true` is the sole operation in its directive, and `clear: false` is invalid rather than an implicit operation. Forbid `clear` combined with `set`, `add`, or `remove`. Permit `add` and `remove` together only with a declared order; use remove-then-add and reject a label appearing in both to avoid ambiguous intent. Treat an empty `set` as an intentional empty set. Apply namespace operations independently. Do not let a method's capability override accidentally erase its inherited feature labels.

Use lexical defaults only along a documented containment chain, for example repository policy → package → file/module → class → method. Distinguish a declaration's own labels from defaults for its descendants. A class's observed union of child labels is a derived report field; never feed it back as the defaults that produced those child labels. Reject equal-precedence conflicting defaults. If glob rules are supported, give them explicit priorities and report the winning rule for each unit.

Example normalized sidecar fragment:

```json
{
  "annotations_version": "1",
  "bindings": [
    {
      "symbol": "example:inventory/ReservationService",
      "defaults": {"features": {"set": ["inventory.reserve"]}}
    },
    {
      "symbol": "example:inventory/ReservationService.reconcile()",
      "labels": {"features": {"set": ["inventory.reconcile"]}},
      "provenance": {"origin": "inferred", "evidence": ["reconciliation entrypoint and state updates"]}
    },
    {
      "symbol": "example:time/parseDate(text)",
      "labels": {
        "features": {"clear": true},
        "capabilities": {"set": ["time.parse"]},
        "roles": {"set": ["library"]}
      }
    }
  ]
}
```

The `example:` identities illustrate the adapter's binding format; the repository must define its actual language-specific symbol identifiers. Bindings must resolve to exactly one intended declaration unless the directive explicitly addresses a set of declarations.

Record both `classification` (`classified` or `unknown`) and provenance (`declared`, `inferred`, or `inherited`). Record the source directive, origin unit, and evidence for inferred labels. Confidence, if useful, must have a documented interpretation; avoid fabricated probabilities. Persist a concise evidence pointer instead of requiring a paragraph of intent on every method.

Inherited labels are valid for feature selection. Tag-similarity reports must expose how much mass receives inherited labels, because uniform defaults create agreement by construction. Never describe this agreement as independent validation of cohesion. Keep tag coverage and tag dispersion as distinct outputs.

## 4. Persistent identities

Assign a unique physical definition identity to each indexed unit. Use repository-relative path plus language-aware qualified symbol/signature information, or a persistent UUID bound through the manifest. Support overloads, partial declarations, extension methods, macros, and anonymous units under the adapter contract. Use source spans as locations, not as the sole durable identity.

Keep three concepts separate:

- **Definition identity:** one physical implementation at one source location.
- **Semantic target identity:** a callable or resource referenced across declarations, partial files, or languages.
- **Content fingerprint:** a digest of source or normalized content used for freshness and similarity.

Two identical function bodies in different files have different physical identities. One helper reached from twenty features remains one physical definition. A rename or move may change a path-derived identity; provide a validated old-to-new mapping for baseline continuity rather than matching clones by content and treating them as the same code.

For partial declarations, preserve distinct source fragments and map them to one semantic symbol. Allocate physical mass once. Give external packages and unresolved references explicit kinds; never merge all unresolved targets into a shared dependency named `unknown`, which would manufacture apparent coupling and cohesion.

## 5. Neutral analysis representation

Implement and validate a schema before generating metrics. JSON, JSONL, SQLite, or another repository-appropriate representation is acceptable; the following logical records are required where applicable. Record unsupported fields as unavailable with a reason.

| Record | Required logical fields |
| --- | --- |
| Analysis metadata | Schema and metric versions; repository revision plus dirty/source digest; configuration, taxonomy, annotation, extraction, and corpus hashes; tool versions; selected scope and corpus policy |
| Inventory item | Relative path; language/format; corpus class; source digest; inclusion status/reason; adapter and extraction status; observed byte/token count when available |
| Unit | `id`, semantic symbol identity, path, language, kind, parent, physical containers, source spans, disjoint owned spans, mass by policy, control facts, effective labels, classification, provenance |
| Edge | Source identity, target identity or unresolved expression, kind, evidence location, resolution status, adapter; distinct-edge key and optional call-site identity |
| Resource | Stable identity, kind, granularity, declaration location when present, optional logical parent and aliases |
| Clone family | Family identity, representation/configuration, common-core size, distinct occurrence spans and owners, overlap-allocation status |
| Scope | Stable selector definition, corpus class, direct/footprint mode, graph kinds, direction, reachability depth, external-boundary policy, allocation mode |
| Result | Metric identifier/version, scope identity, parameters, value or null, unit, status/reason, coverage, and contributing evidence |

Use typed edges such as `calls`, `imports`, `type_uses`, `reads`, `writes`, `publishes`, `subscribes`, and `schema_references`. The edge kind must retain its meaning. A foreign key is a schema relationship, not a method call. Maintain `resolved`, `possible`, and `unresolved` resolution classes. List conservative possible targets explicitly; preserve the unknown remainder if target enumeration is incomplete.

Specify whether counts use distinct `(source, target, kind)` relationships or call sites. Both are useful, but a tool may not switch between them while retaining the same metric identifier. Preserve repeated call-site facts if the distinct graph is derived later. State edges point from accessing code to resources; record read, write, and read/write separately or as separate typed edges under one versioned convention.

Validate numeric fields as finite and nonnegative where required. Distinguish zero (`measured absence`), empty (`known empty set`), null (`no applicable value`), and missing (`schema error or unavailable extraction`, according to the field contract). Emit result statuses `ok`, `partial`, `not_applicable`, or `unavailable`; attach a reason to every non-`ok` result. A partial dependency graph does not justify a report of zero coupling.

## 6. Scope and attribution

Construct direct feature implementation from effective `features`. Construct capability and test-support views from their own relations. Construct files, packages, systems, and repository views from declared selectors. Use physical definition identities when unioning scopes, so overlapping views do not duplicate source mass.

Derive dependency footprints with explicit edge types, direction, maximum depth, external-package boundaries, and treatment of possible targets. Depth zero is direct implementation. A footprint describes statically reachable support, not proof that every execution traverses it. Do not rewrite direct feature annotations with the footprint's labels.

Support inclusive attribution and allocated attribution as separate modes. Inclusive feature totals may overlap. Allocated contribution must distribute each primitive cost once across memberships at one selected taxonomy resolution, with explicit shared-capability and unknown accounting buckets for residual mass. Those accounting buckets are report categories, not feature annotations. Do not add ancestor and descendant feature totals as if disjoint.

Define physical-container ownership at every level used by a metric. If logical systems overlap, use selector membership rather than pretending they form a partition. Recompute nonadditive statistics on a selected scope; do not add entropies, densities, connected-component counts, or pairwise compression values as though they were primitive costs.

## 7. Coverage and validity

Report inventory coverage, extraction coverage, annotation coverage, and relationship-resolution coverage separately. Each must include numerator, denominator, unit, and exclusions. Count-based unit coverage and mass-weighted coverage answer different questions; report both when their denominator is available.

Unknown units stay in the denominator for annotation coverage. Classified capability-only utilities count as classified, but not feature-tagged. Count inherited and inferred mass separately. Excluded generated/vendor files are accounted for in inventory but outside the declared analysis denominator. Reject stale annotation bindings and stale extraction artifacts after source changes.

When parsing fails, the number of missing symbols is unknown. Do not claim 100% repository symbol coverage using only the successfully parsed symbols as the denominator. Report physical-file or byte coverage for the affected inventory plus the observed symbol coverage conditional on successful extraction. A lexical fallback may supply size while dependency and control metrics remain unavailable.

Require the index and current inventory to agree on new, deleted, renamed, and modified files. Lint invalid registry IDs, ambiguous bindings, orphan directives, incompatible operation combinations, conflicting defaults, unclassified units, and policy-disallowed exclusions. Completion requires all relevant inventory items accounted for and every required supported unit classified. If a language or region remains unsupported, produce a precise gap record and partial status; a clean lint exit must never conceal an incomplete scope.
