# Metric contracts

Use these definitions to implement the repository's metric registry. Treat the tag, graph, redundancy, and ranking definitions below as specified measurement variants; do not present them as canonical Chidamber–Kemerer LCOM or a validated universal measure of software quality.

## Contents

1. Measurement records and shared conventions
2. Size and control
3. Dependencies and cycles
4. Persistence and structural connectedness
5. Tag mixing and feature scattering
6. Clone redundancy
7. Compression comparisons
8. Aggregation and attribution
9. Ranking profiles and configurable expressions
10. Required numerical checks
11. Primary references

## 1. Measurement records and shared conventions

### Identity, membership, and ownership

Let \(U\) be the set of physical code units extracted from one repository snapshot. Give each unit a unique identity tied to its source location and resolved declaration. Identical text in two locations is two units; one function referenced by ten callers is one unit.

Let \(m_u\geq0\) be the unit's owned mass. Partition counted source regions so nested declarations do not cause their bodies to be counted again in enclosing declarations. A physical container's total is the union of owned regions, not a sum of overlapping AST subtrees. Attribute top-level statements and declaration-only source explicitly.

Let \(F_u\) and \(K_u\) be the effective feature and capability sets, respectively, after applying annotation precedence, inheritance, and hierarchy resolution. Preserve label provenance independently. An absent classification is unknown; a deliberately empty feature set on a classified capability is known and feature-inapplicable.

Represent a scope \(S\subseteq U\) by physical identities. A direct feature scope includes units with that effective feature, including configured descendants. A dependency footprint adds units reachable through specified edge kinds and direction up to a recorded depth. Do not relabel reached units as direct implementations. Apply set union before measuring overlapping scopes.

Use one explicit container level per comparison: file, class, package, service, or another configured mapping. Recompute results when that mapping changes.

### Required metric record

For each result, emit at least:

~~~json
{
  "metric_id": "dependency.outgoing",
  "definition_version": "1",
  "scope_id": "feature:inventory.reservation",
  "value": 17,
  "unit": "distinct_typed_edges",
  "status": "ok",
  "coverage": {
    "eligible_units": 12,
    "measured_units": 12,
    "unresolved_references": 0
  },
  "configuration_hash": "...",
  "snapshot_id": "...",
  "evidence": []
}
~~~

Permit statuses **ok**, **partial**, **not_applicable**, and **unavailable**. Use null for unavailable and inapplicable values. A measured zero is a result, not a substitute for a failed parser, missing extractor, or unknown tag. A partial result may include its measured value and explicit covered domain; do not describe it as the whole-scope total. Do not assume a partial ratio is a lower bound.

Record the extractor/tool versions, representation, source exclusions, edge policy, label hierarchy resolution, ranking profile, and configuration hash in the enclosing run manifest. Hash the effective configuration, including defaults, and the metric-definition version. Pin compressor settings and runtime/library versions when they affect bytes. Separate elapsed time and timestamps from deterministic result content.

Maintain both unit and mass coverage where mass is available. Report inventory coverage separately: a parser cannot establish completeness by excluding files it failed to parse. Compare mixed-language measurements only under an explicit representation policy; otherwise group by language/adapter. AST-node counts from different grammars are not automatically equivalent units.

### Defaults and parameters

Use unweighted counts unless a named configuration explicitly supplies weights. Every optional weight, denominator, threshold, normalization, graph level, and source exclusion must appear in the resolved configuration. Retain raw components alongside transformed scores.

Treat integer counts as exact. Define a fixed tolerance for floating-point validation. For empty ratios return not_applicable; for empty additive scopes return zero only if their emptiness is established by a complete inventory.

## 2. Size and control

### size.mass

**Inputs:** owned regions, selected representation, source inclusion policy.

\[
V(S)=\sum_{u\in S}m_u.
\]

**Unit:** owned semantic AST nodes, canonical tokens, or another named mass unit. Choose one representation for each comparable series. Avoid bytes or lines as a hidden substitute.

**Parameters:** node/token rules; comments, annotations, generated code, vendor code and tests policy; nested ownership; language adapter version.

**Aggregation:** additive over disjoint physical units. For overlapping scopes, union before summing. For an allocated portfolio, apply the allocation rule in section 8.

**Edge cases:** incomplete extraction yields partial/unavailable. Zero-mass units may exist and should still appear in unit-coverage reports.

### control.decisions

For a supported cyclomatic-complexity convention:

\[
B(S)=\sum_{u\in S_{\mathrm{callable}}}\max(0,CC(u)-1).
\]

Subtract the per-callable base so introducing a straight-line helper does not itself add a branch. Define CC increment rules explicitly for conditionals, boolean operators, pattern matching, exception handlers, loops and language-specific constructs. Do not mix incompatible tool conventions under one definition version.

**Unit:** decision increments. **Aggregation:** additive with exclusive ownership of nested bodies.

A direct decision-node count may implement the same metric only when it matches the documented CC convention. Unknown CC is unavailable, not zero. Attribute executable top-level regions to synthetic callable units where the adapter supports them.

### control.nesting and optional local metrics

A possible explicit nesting variant is

\[
N(S)=\sum_{d\in Decisions(S)}depth_{\mathrm{control}}(d),
\]

with outermost depth zero and a documented definition of nesting constructs. Report it as a separate metric. A cognitive-complexity tool may be exposed under its own metric ID and version; do not silently substitute this formula for that tool's algorithm.

Also expose supported native metrics such as maximum callable mass, parameter count, or maximum nesting. Declare whether each is a sum, maximum, distribution, or scope recomputation. A maximum over no eligible units is not_applicable.

Derived **control.decision_density** is \(B(S)/V(S)\) using mass covering the same eligible code. Record numerator and denominator. Do not divide a partial control count by complete repository mass.

## 3. Dependencies and cycles

### Edge contract

Represent a resolved edge as \((u,v,t)\), where \(t\) is a kind such as call, type-use, import, state-read, or state-write. Deduplicate identical triples when measuring distinct relationships. Call-site frequency is a separate metric.

Keep external targets and unresolved references distinguishable. Count unresolved occurrences separately, but do not invent a distinct target for each unresolved spelling. Retain uncertain candidate-target sets as uncertain evidence, not confirmed edges.

### dependency.outgoing, dependency.incoming, dependency.boundary

For the configured edge-kind set \(T\):

\[
D_{\mathrm{outgoing}}(S)=
|\{(u,v,t)\in E:u\in S,\ t\in T\}|.
\]

\[
D_{\mathrm{incoming}}(S)=
|\{(u,v,t)\in E:v\in S,\ t\in T\}|.
\]

\[
D_{\mathrm{boundary}}(S)=
|\{(u,v,t)\in E:u\in S,\ v\notin S,\ t\in T\}|.
\]

**Unit:** distinct typed edges. A target-count variant unions target identities instead and must have a different metric ID.

**Aggregation:** outgoing edges can be charged to sources and incoming edges to targets. Boundary edges require recomputation for the selected scope. The boundary of a whole repository can contain no internal edges even when its dependency burden is large; retain outgoing burden as a separate measurement.

**Parameters:** kinds, direction, graph granularity, first-party/external policy, treatment of possible dispatch targets, self-edges. Keep dependency kinds separate or record their explicit union; a call and a type-use may be two typed relationships.

More consumers increase incoming burden, not necessarily outgoing burden. Do not treat a widely used date parser as implementing every consuming feature.

Optional hierarchy cost:

\[
d(u,v)=\sum_\ell\beta_\ell
\mathbf1[container_\ell(u)\ne container_\ell(v)],
\]

\[
D_{\mathrm{hierarchy}}(S)=
\sum_{(u,v,t)\in E:u\in S}w_t(1+d(u,v)).
\]

Require explicit nonnegative \(\beta_\ell,w_t\); omit this metric until configured. Its units are configured cost units, not an empirical estimate of hours.

### cycle.edge_burden

Construct a directed graph at one recorded granularity and compute strongly connected components (SCCs) on the full included graph. With unit edge weights:

\[
Y=\sum_{(u,v,t)\in E}
\mathbf1[SCC(u)=SCC(v)\land |SCC(u)|>1].
\]

**Unit:** distinct edges internal to nontrivial SCCs. This counts cyclic participation, not the number of simple cycles.

**Parameters:** graph level/kinds, deduplication, self-loop policy. The definition above excludes singleton self-loops; expose them separately or version a variant that includes them. Separate callable recursion from package/service cycles.

**Aggregation:** compute globally, charge participating edges to their source, then select or allocate those charges into feature/file views. Do not recompute only inside each feature and thereby lose cross-feature cycles.

For collapsed package edges, preserve contributing source units. Allocate each counted package edge once across its distinct source contributors, or choose a named alternative. Do not count one package edge once per underlying call while reporting package-edge units. Scope-induced SCCs can be an additional diagnostic with a distinct ID.

## 4. Persistence and structural connectedness

### state.read_resources and state.write_resources

Let \(R_u,W_u\) be distinct statically identified logical resources read/written by unit \(u\). Define:

\[
R(S)=\bigcup_{u\in S}R_u,\qquad
W(S)=\bigcup_{u\in S}W_u.
\]

Report their cardinalities separately, and optionally the cardinality of their union.

**Units:** resources at the configured granularity. Examples are database/table, table/column, document collection, cache namespace, or an explicit domain-state mapping. Preserve the underlying schema and access evidence.

**Aggregation:** set union, then count. Reading the same resource in two units does not create two resources. A per-unit access-burden variant can instead sum distinct unit/resource edges.

**Parameters:** physical versus logical resource identity, read/write classification, accessor propagation depth, SQL/ORM adapter, key/predicate precision. Treat migrations separately from application runtime access.

An unqualified database connection, session, repository class, or generic execute method is not evidence that two functions access the same state. Resolve supported calls through these accessors; retain unresolved accesses separately. A shared table does not establish access to the same row.

### state pair overlap

For scopes \(A,B\), emit explicit sets and counts:

\[
Q_{WW}=|W(A)\cap W(B)|,
\]

\[
Q_{WR}=|(W(A)\cap R(B))\cup(R(A)\cap W(B))|,
\]

\[
Q_{RR}=|R(A)\cap R(B)|.
\]

These categories can overlap; do not sum them as disjoint resource totals. Use union cardinality for a total. A Jaccard variant divides a chosen intersection by its chosen union. Return not_applicable if both corresponding resource sets are empty, and partial if access extraction is incomplete.

### structure.disconnectedness

Choose one undirected internal relation graph on units in scope \(S\). Derive it from resolved calls, or from calls plus specifically configured qualified shared-state relationships. Report the chosen relation; do not connect everything merely because it shares logging, a session, or a common client type.

Let components have masses \(M_1,\ldots,M_k\). Define:

\[
D_{\mathrm{components}}(S)=
\frac{\sum_{a<b}M_aM_b}
{\sum_{u<v,\ u,v\in S}m_um_v}.
\]

For equal positive unit masses and component sizes \(n_a\), this is

\[
\frac{n^2-\sum_a n_a^2}{n(n-1)}.
\]

**Unit/domain:** proportion in \([0,1]\), interpreted as the mass-weighted fraction of distinct unit pairs lying in different components.

**Aggregation:** recompute on the selected graph, not average per-file values.

**Edge cases:** zero denominator is not_applicable, including fewer than two positive-mass units. A connected chain and a clique both yield zero. One bridge can join components; do not interpret the metric as a complete semantic-cohesion test. Incomplete edges can inflate disconnectedness; label it partial, not an exact upper bound unless soundness conditions justify that claim.

## 5. Tag mixing and feature scattering

### tag.mixing

Choose one namespace and hierarchy resolution. For physical container \(C\), let \(A_C\) contain units with a known, nonempty label profile in that namespace and positive mass. Define:

\[
p_u=\frac{m_u}{\sum_{v\in A_C}m_v},\qquad
d_J(u,v)=1-\frac{|T_u\cap T_v|}{|T_u\cup T_v|},
\]

\[
T(C)=\sum_{u\in A_C}\sum_{v\in A_C}p_up_v\,d_J(u,v).
\]

Include ordered pairs and self-pairs; self-distance is zero. This convention makes the result invariant to subdividing a unit into identically tagged fragments with conserved mass.

**Unit/domain:** expected Jaccard distance, \([0,1]\). This is a proposed responsibility-mixing metric, not original CK LCOM.

**Parameters:** feature/capability namespace, hierarchy depth or explicit projection, container level, mass representation, inherited/explicit label filter. Do not mix role labels into feature sets.

**Coverage:** report classified, unknown, and intentionally inapplicable masses separately. An explicitly capability-only unit has no feature-mixing profile; it remains eligible for capability mixing. Do not turn every unknown into one shared “unknown” tag and then report cohesion.

**Edge cases:** a known population with no eligible positive mass is not_applicable; one eligible unit gives zero by definition. If no value can be measured because positive-mass labels or required mass are unknown, report unavailable. If a known eligible subset can be measured while other labels/mass remain unknown, report partial. Inherited tag agreement is valid for this descriptive distribution but is not independent evidence that the inherited container boundary is appropriate.

Do not measure shared-feature binary cohesion inside a slice selected precisely for that shared feature: the result is predetermined. Compute mixing in physical containers and inspect feature exposure to it.

### tag.mixing_exposure

At one fixed container level, charge eligible unit \(u\):

\[
h_u=m_u\,T(container(u)).
\]

Then \(H(S)=\sum_{u\in S}h_u\).

**Unit:** mass times tag-distance. **Aggregation:** additive charges after fixing the container measurements. Pooling containers and recomputing mixing answers a different question.

If a container measurement is partial, preserve that status in its charges. Do not silently charge unclassified/inapplicable units or combine class, file, package, and service exposure as independent observations.

Filter the charged population with the same namespace, hierarchy projection, provenance policy, and positive-mass eligibility used for container mixing. The portable kernel requires this caller-side filtering, validates optional `tags`/`eligible` facts when present, and accepts container result records to propagate partial status. Do not pass an entire file's population simply because its container has a numeric value.

### feature.scattering_entropy and feature.effective_containers

For feature \(f\), choose direct implementation or dependency footprint, an allocation mode, and a container level. Let \(m_{f,c}\) be its mass in container \(c\), and \(p_{f,c}=m_{f,c}/\sum_c m_{f,c}\).

\[
H_f=-\sum_{c:p_{f,c}>0}p_{f,c}\ln p_{f,c},
\qquad
N_f=e^{H_f}.
\]

**Units:** nats and effective number of containers. A feature wholly in one container has \(N_f=1\); equal mass in four has \(N_f=4\).

**Aggregation:** recompute from the distribution. Do not average entropies or effective counts. Empty total mass is not_applicable. Do not normalize by the repository's total container count unless defining a separate variant; adding unrelated containers would alter that denominator.

Use inclusive membership for dependency-footprint scattering unless a separate footprint-allocation policy is defined. Direct-feature allocation does not automatically assign shared dependencies to their consumers. Scattering is a location measurement; the ranking policy decides whether a comparison should sort on it.

## 6. Clone redundancy

### clone.excess_mass

Let each accepted clone family \(g\) contain \(k_g\ge2\) distinct physical occurrences of a common core of size \(s_g\).

\[
R_g=(k_g-1)s_g,\qquad R=\sum_gR_g.
\]

Charge each occurrence symmetrically:

\[
r_{g,i}=(1-1/k_g)s_g.
\]

**Unit:** common-core tokens/nodes, consistent with the detector's representation. Do not subtract token redundancy from AST mass without an explicit conversion.

**Inputs:** clone families, occurrence source ranges, common-core evidence, chosen nonoverlap policy. Hash equality is candidate evidence; verify the canonical bodies before treating hashes as identical code.

**Parameters:** exact versus normalized versus near-clone detector, minimum core size, identifier/literal normalization, included source categories, matching thresholds, overlap policy.

A deterministic conservative overlap policy is: sort families by descending estimated excess mass, then descending common-core size, then stable family identity; accept a family only if none of its charged core positions overlaps previously accepted positions. This is a policy, not a claim of optimal packing. Implementing a better policy requires a distinct version and the same no-double-charge invariant.

For near clones, specify exactly which positions constitute the common core and charge only that measured core. If a detector cannot provide compatible core mass, report its similarity findings separately rather than inventing redundant volume.

The portable kernel validates contiguous accepted core spans only. A near-clone adapter with noncontiguous cores must implement position/span-set validation or use a declared conservative bounding-span policy; do not present that policy as exact nonoverlap of charged positions. Never create singleton clone families for ordinary reused definitions; pass an empty family list when no clones exist.

**Aggregation:** calculate families globally and attribute occurrence charges to the owning units/regions. Sum charges for scope views. A scope-local clone search is a different metric because it drops occurrences outside the scope.

A single date-parser definition used by twenty features contributes no clone family. Two identical parser definitions in distinct locations contribute two occurrences. Count actual source identity, not caller count or unique contents.

Derived **clone.excess_density** divides redundant mass by analyzed mass in the same representation. Retain global family IDs so a user can reconstruct the charged total.

## 7. Compression comparisons

### Representations and serialization

Use compression as a reproducible comparison of source-pattern redundancy. Choose a canonical representation independently of feature labels: strip annotation payloads, comments and documentation when configured; apply a specified token/identifier/literal normalization.

For each selected physical unit, produce canonical UTF-8 bytes. Sort units by source identity, omit identities/paths/tag metadata from compressed content, omit records with empty canonical payloads, and concatenate length-prefixed byte records. Fix the length-prefix encoding and delimiter policy. Include separate physical occurrences even when their canonical bytes are identical. Preserve physical residual-unit counts separately from nonempty payload counts.

Pin codec, compression level, window, framing and runtime/library version. The portable kernel uses its documented framing; repository implementations must match its test vectors or version their different serialization. Source moves can change ordering and compressed sizes under this convention; do not claim rename invariance.

### compression.residual_gain and compression.ncd

For scopes \(A,B\), remove shared physical code before looking for duplicated representations:

\[
O=A\cap B,\quad A^\circ=A\setminus O,\quad B^\circ=B\setminus O.
\]

Let \(x,y\) be the serialized residuals. Let \(C(x)\) denote the compressed byte length and use symmetric joint size

\[
C_{\mathrm{sym}}(x,y)=\min(C(x\Vert y),C(y\Vert x)).
\]

Define:

\[
G(A,B)=C(x)+C(y)-C_{\mathrm{sym}}(x,y),
\]

\[
NCD(A,B)=
\frac{C_{\mathrm{sym}}(x,y)-\min(C(x),C(y))}
{\max(C(x),C(y))}.
\]

**Units:** bytes saved and dimensionless compression distance.

Retain raw \(G\), including negative values. A named positive-gain transform may use \(\max(0,G)\) for ranking; do not silently clamp the underlying observation. Real compressor headers, finite windows, and concatenation effects can produce results outside idealized bounds. Report them, and do not call NCD a calibrated probability.

**Edge cases:** an empty residual or zero canonical payload bytes on either side is not_applicable for residual similarity; report shared-source size separately. Report canonical payload byte counts separately from framed/compressed sizes. Apply configurable minimum input sizes to canonical payloads to avoid ranking tiny header-dominated pairs; expose the filter and excluded pair count. Zero denominator is not_applicable.

Optional **compression.smaller_input_gain** is \(G/\min(C(x),C(y))\), with its own units and definition. \(G/(C(x)+C(y))\) is another variant, but identical idealized streams yield about one-half under that denominator, not one.

Report existing shared-source mass separately, optionally as

\[
V(A\cap B)/V(A\cup B).
\]

Do not confuse implemented sharing with residual source similarity. Do not deduplicate separate files by content before computing residuals.

**Aggregation:** evaluate the specific pair. Never sum pairwise gains into repository redundancy; one recurring pattern appears in many pairs. Use clone-family attribution for an additive redundancy ledger.

**Scale controls:** an exhaustive \(n\)-feature comparison has \(n(n-1)/2\) pairs. Candidate indexing, size limits, and sampling are permitted only with explicit candidate-selection configuration, deterministic seeds, evaluated/possible pair counts, and status indicating non-exhaustive search. A missing pair is not a zero-gain pair.

## 8. Aggregation and attribution

Distinguish inclusive membership from conserved allocation.

For additive unit contribution \(c_u\):

\[
C_{\mathrm{inclusive}}(f)=\sum_{u:f\in F_u}c_u.
\]

Totals may overlap. For an allocated portfolio, choose coefficients \(a_{u,f}\ge0\) summing to one across the portfolio buckets:

\[
C_{\mathrm{allocated}}(f)=\sum_u a_{u,f}c_u.
\]

Equal allocation among a unit's direct features is \(a_{u,f}=1/|F_u|\). Route intentionally feature-inapplicable units to a shared-capability bucket and unknown units to an unknown bucket. These are accounting buckets, not tags used for cohesion. Record alternatives explicitly. At one hierarchy resolution, allocate once to a disjoint feature frontier; do not allocate simultaneously to both an ancestor and its descendant and then sum them.

For group/edge contributions \(q\), first allocate cost \(\mu_q\) with \(o_{q,u}\ge0\), \(\sum_u o_{q,u}=1\):

\[
c_u=\sum_q \mu_q o_{q,u}.
\]

Clone occurrence charges and cycle-edge source charges are examples. Add only quantities with compatible units, or use explicit ranking transformations with dimension declarations.

| Metric shape | Aggregation rule |
| --- | --- |
| Mass, decisions, source-attributed edge/clone charges | Sum disjoint contributions |
| Distinct resources or target sets | Union identities, then count |
| Densities | Pool compatible numerators and denominators |
| Tag mixing and entropy | Recompute distributions |
| Maximum local burden | Maximum over eligible units |
| SCC participation | Preserve chosen whole-graph calculation and attribution |
| Scope disconnectedness or boundary cut | Recompute on selected scope |
| Pair compression | Re-evaluate pair; no additive repository total |

Keep implementation footprint and allocated cost distinct. Adding dependencies to a feature's footprint expands its included code without granting that feature ownership of those dependencies. Overlapping systems/services require the same explicit choice as overlapping features.

## 9. Ranking profiles and configurable expressions

Provide rankings even when no composite weights are configured. Include stable tie-breaking by scope identity and sort comparable scope types together.

Useful built-in profiles:

| Profile | Ordering |
| --- | --- |
| Largest implementation | Descending size.mass |
| Highest control burden | Descending control.decisions, then size.mass |
| Highest control density | Descending control.decision_density, then control.decisions |
| Largest redundant contribution | Descending clone.excess_mass, then size.mass |
| Greatest cyclic participation | Descending cycle.edge_burden, then dependency.outgoing |
| Most mixing exposure | Descending tag.mixing_exposure, then size.mass |
| Largest residual pair similarity | Descending positive residual gain, then common detector evidence |

Lexicographic ordering expresses a policy without pretending the columns have a natural exchange rate. Specify whether partial results are excluded or displayed in a separate group. Never let unavailable values win a ranking by treating null as zero.

For a configured pair-ranking function:

\[
\rho_{\lambda,\epsilon}(A,B)=
\frac{\max(0,G(A,B))}
{\epsilon+\lambda k(A,B)},
\qquad \epsilon>0,\ \lambda\ge0.
\]

Define \(k\) explicitly: for example, the count of distinct resolved call edges in either direction between the disjoint direct scopes. Alternatively use shared dependency targets or qualified shared-state overlap under another named profile. State whether connectivity includes existing shared units or uses the same residual scopes. These choices change the question.

Declare units. If \(k\) is an edge count and \(\lambda\) is dimensionless, \(\epsilon\) is in edge-count units and the result is bytes per adjusted edge. If \(k\) is first normalized by a fixed reference scale, both denominator terms can be dimensionless. Never add an unexplained count to a byte quantity. Report \(G,k,\lambda,\epsilon\) beside every score.

For optional composite profiles:

\[
\rho_{\mathbf w}(S)=\sum_jw_j\,\phi_j(M_j(S)).
\]

Require explicit weights and transformations. Keep scales fixed/versioned; do not recompute min/max scales from each current repository snapshot. Do not add both cohesion and its exact complement as supposedly independent evidence.

Implement configurable expressions with a restricted parsed AST or declarative operator tree: numeric constants, registered metric names, arithmetic, safe divide, min/max and explicitly allowed transforms. Disallow arbitrary evaluation, imports, attribute access, file access and function calls outside the allowlist. Propagate null/status; define division-by-zero, overflow and nonfinite-number behavior. Record the full expression and parameter resolution.

Freeze definitions, inclusion policy, configuration and taxonomy for before/after comparisons. If any changes, report the series as incompatible or remeasure both snapshots under the same definition. A lower score caused by retagging, reclassification, changed exclusions, or weaker extraction must not masquerade as a code improvement.

## 10. Required numerical checks

Implement small hand-checkable tests and run the portable kernels where applicable:

- A physical helper shared by two scopes is counted once in their union and disappears from both compression residuals.
- Two identical bodies at distinct source locations remain two clone occurrences.
- For a family with three occurrences of core size 12, total excess is 24 and each occurrence charge is 8.
- Nested declarations conserve total owned mass.
- Splitting mass 10 into identically tagged masses 4 and 6 preserves tag.mixing.
- Two equal-mass units with disjoint tags have tag.mixing \(1/2\); one eligible unit has zero.
- One connected chain and one clique both have structural disconnectedness zero; four equal isolated units yield one.
- Four equally occupied feature containers have effective count four; a single occupied container has one.
- A dependency cycle crossing two feature boundaries remains visible in both attributed views.
- Allocated contributions including shared/unknown buckets sum to repository contributions; inclusive views are not required to.
- Adding an unrelated container does not change an existing feature's unnormalized scattering.
- Missing parse results, unresolved accesses and unknown labels cannot improve a score by becoming zero.
- Expression division by zero, unavailable inputs, and nonfinite outputs return defined statuses.
- Candidate-limited pair searches disclose their incomplete evaluation domain.
- Repeated execution with identical inputs/configuration produces identical deterministic payloads.

## 11. Primary references

Use these references to identify established algorithms, not to imply that the proposed combined framework has their empirical validation.

- Chidamber and Kemerer, *A Metrics Suite for Object Oriented Design* (1994): https://sites.pitt.edu/~ckemerer/CK%20research%20papers/MetricForOOD_ChidamberKemerer94.pdf. Original field-based LCOM and coupling differ from the label-based variants here.
- Cilibrasi and Vitányi, *Clustering by Compression*: https://arxiv.org/abs/cs/0312044. NCD motivates the compression-distance calculation; practical compressors and framing remain explicit implementation choices.
- SonarSource metric definitions: https://docs.sonarsource.com/sonarqube-server/user-guide/code-metrics/metrics-definition. Consult the pinned tool version when exposing its complexity or duplication metrics.
- Li and Thompson, *Similar Code Detection and Elimination for Erlang Programs*: https://kar.kent.ac.uk/30703/. Anti-unification is an optional mechanism for near-clone/common-core discovery.
- Bowers et al., *Top-Down Synthesis for Library Learning*: https://mlb2251.github.io/stitch.pdf. Optional abstraction-cost extensions must account for both a new abstraction and rewritten callers; they are not prerequisites for this static measurement framework.
