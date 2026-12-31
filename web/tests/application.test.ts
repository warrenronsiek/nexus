// @vitest-environment jsdom
// @feature audit-registry
// @spec docs/features/audit-registry.md
// @feature observability-ui
// @feature delivery-coordination
// @spec docs/features/delivery-coordination.md
// @spec docs/features/observability-ui.md
// @boundary browser-test: exercise the compiled Elm program against the closed HTTP read contract.
import { readFileSync } from "node:fs";
import { URL as NodeUrl } from "node:url";
import { expect, it, vi } from "vitest";
import { Elm } from "virtual:nexus-elm";
import { renderChart } from "../src/charts";
import { checkTicketNavigation, ticketReaders } from "./ticket-fixture";
import { checkHookNavigation, checkTicketFiring, hookReaders } from "./hook-fixture";

interface RequestBody { project_id?: string; username?: string; password?: string; query?: { kind: string; after?: string; include_payload?: boolean; event_id?: string; range?: string; work_session_id?: string; agent?: string; run_id?: string; attempt_id?: string; scope?: string; target?: {kind: string; id?: string; subject?: {scope: string; id: string}}; session_id?: string; subject?: {kind: string; id: string}; filter?: { kind?: string; bucket?: string; group_by?: string; measure?: { kind: string } } } }
const requests: { url: string; body: RequestBody; timeout: number }[] = [];
const completions: string[] = [];
const failedReadKinds = new Set<string>();
let configuredInterval = 30000;
let browserTraceContent = false;
let browserExecutionContent = false;
let remoteViewer: { default_project_id: string; global_project_reads: false } | null = null;
function fixture(name: string): string {
  return readFileSync(new NodeUrl(`./fixtures/${name}.json`, import.meta.url), "utf8");
}
function response(url: string, body: RequestBody): string {
  if (url.endsWith("/session")) return '{"authenticated":false}';
  if (url.endsWith("/login")) return JSON.stringify({ authenticated: body.username === "observer" && body.password === "fixture-password", username: "observer", trace_browser_content: browserTraceContent, execution_browser_content: browserExecutionContent, ...remoteViewer });
  if (url.endsWith("/logout")) return '{"authenticated":false}';
  return readFixture(body);
}
type ReadQuery = NonNullable<RequestBody["query"]>;
const deliveryDetails: Readonly<Record<string, string>> = { contribution: "delivery_contribution" };
const deliveryLists: Readonly<Record<string, string>> = { rollout: "delivery_rollouts", remediation: "delivery_remediations" };
const fixtureReaders: Readonly<Record<string, (query: ReadQuery) => string>> = {
  coordination: coordinationFixture,
  runner_inventory: query => fixture(query.after ? "runner_inventory_next" : "runner_inventory"),
  coordination_summary: () => fixture("coordination"),
  skill_usage: () => fixture("usage"),
  trace_status: () => JSON.stringify({ ok: true, pending_batches: 1, scopes: [{ application_id: "dispatch", environment: "production", agent_id: "mail-ingest" }] }),
  trace_usage: () => JSON.stringify({ ok: true, usage: [{ application_id: "dispatch", environment: "production", agent_id: "mail-ingest", kind: "skill", name: "classify-mail", version: null, calls: 2, succeeded: 1, failed: 0, incomplete: 1 }], next_cursor: null }),
  trace_calls: () => JSON.stringify({ ok: true, calls: [{ application_id: "dispatch", environment: "production", trace_id: "conversation-1", agent_id: "mail-ingest", kind: "skill", name: "classify-mail", version: "1", invocation_id: "skill-2", started_event_id: "event-2", occurred_at: "2026-11-01T00:00:00Z", outcome: "failed" }], next_cursor: null }),
  trace_get: query => query.event_id ? JSON.stringify({ ok: true, events: query.event_id === "event-pending" ? [] : [{ trace_id: "conversation-1", event_id: "event-2", agent_id: "mail-ingest", kind: "skill_started", has_payload: true, payload_state: "available", name: "classify-mail", occurred_at: "2026-11-01T00:00:00Z", ...(query.include_payload ? { payload: { message: "restricted trace body" } } : {}) }], next_cursor: null }) : fixture("trace_execution"),
  ui_preferences: () => JSON.stringify({ok: true, refresh_interval_ms: configuredInterval}),
  code_map: query => codeMapFixture(query.filter),
  delivery_get: query => fixture(deliveryDetails[query.subject?.kind ?? ""] ?? query.kind),
  delivery_list: query => fixture(deliveryLists[query.filter?.kind ?? ""] ?? query.kind),
  ...hookReaders(fixture),
  ...ticketReaders(fixture),
  work_dashboard: query => fixture(query.work_session_id ? "work-session" : query.kind),
  eval_dashboard: query => fixture(query.agent ? "eval-group" : query.kind),
};
function readFixture(body: RequestBody): string {
  if (!body.query) throw new Error("Browser read omitted its closed query");
  const reader = fixtureReaders[body.query.kind];
  return reader ? reader(body.query) : fixture(body.query.kind);
}
function coordinationFixture(): string {
  const focusedDelivery = window.location.pathname.endsWith("/pull-requests") && window.location.search.includes("record=");
  return JSON.stringify({ ...JSON.parse(fixture(focusedDelivery ? "delivery_coordination" : "coordination")), refresh_interval_ms: configuredInterval });
}
function codeMapFixture(filter: NonNullable<RequestBody["query"]>["filter"]): string {
  const body = JSON.parse(fixture(filter?.bucket ? "code_map_drill" : "code_map"));
  body.map.group_by = filter?.group_by ?? "file";
  if (filter?.measure?.kind === "published") {
    body.map.measure = filter.measure;
    body.map.title = "Branch load";
  }
  return JSON.stringify(body);
}
class FixtureXhr extends EventTarget {
  status = 200;
  statusText = "OK";
  response = "";
  responseURL = "";
  timeout = 0;
  private url = "";
  open(_method: string, url: string): void { this.url = url; this.responseURL = url; }
  setRequestHeader(): void {}
  getAllResponseHeaders(): string { return "content-type: application/json\r\n"; }
  abort(): void {}
  send(raw: string | undefined): void {
    const body = raw ? JSON.parse(raw) as RequestBody : {};
    requests.push({ url: this.url, body, timeout: this.timeout });
    try {
      this.status = body.query && failedReadKinds.has(body.query.kind) ? 503 : 200;
      this.response = this.status === 503 ? '{"error":"Fixture read unavailable"}' : response(this.url, body);
    }
    catch (error) { throw new Error(`Fixture failed for ${body.query?.kind}: ${String(error)}`); }
    setTimeout(() => { completions.push(`${this.url} ${this.response.length}`); this.dispatchEvent(new Event("load")); }, 0);
  }
}
function input(name: string, value: string): void {
  const element = document.querySelector<HTMLInputElement>(`input[name=${name}]`)!;
  element.value = value;
  element.dispatchEvent(new Event("input", { bubbles: true }));
}
async function content(value: string): Promise<void> {
  await vi.waitFor(() => expect(document.body.textContent, JSON.stringify({ requests: requests.map(request => ({ url: request.url, query: request.body.query })), completions })).toContain(value));
}
async function navigate(screen: string, expected: string): Promise<void> {
  document.querySelector<HTMLAnchorElement>(`nav a[href^="/ui/${screen}"]`)!.click();
  await content(expected);
}
function row(value: string): void {
  const element = [...document.querySelectorAll<HTMLButtonElement>(".record-row, .bar-row")].find(button => button.textContent?.includes(value));
  expect(element).toBeDefined(); element!.click();
}
function pick(caption: string, value: string): void {
  const picker = document.querySelector<HTMLSelectElement>(`select[aria-label='${caption}']`)!;
  expect(picker).not.toBeNull();
  picker.value = value; picker.dispatchEvent(new Event("input", { bubbles: true }));
}
async function chartClick(chart: string, label: string): Promise<void> {
  await vi.waitFor(() => expect([...document.querySelectorAll(`#${chart} [role=button]`)].some(group => group.textContent?.includes(label))).toBe(true));
  [...document.querySelectorAll<SVGGElement>(`#${chart} [role=button]`)].find(group => group.textContent?.includes(label))!.dispatchEvent(new MouseEvent("click", { bubbles: true }));
}

async function loginProgram(expectedProject = "fixture-project"): Promise<void> {
  vi.stubGlobal("XMLHttpRequest", FixtureXhr);
  document.body.replaceChildren(Object.assign(document.createElement("div"), { id: "app" }));
  const app = Elm.Main.init({ node: document.getElementById("app")!, flags: null });
  app.ports.charts.subscribe(charts => requestAnimationFrame(() => charts.forEach(chart => {
    const host = document.getElementById(chart.id);
    if (host) renderChart(host, chart, event => app.ports.chartSelection.send(event));
  })));
  await content("Welcome to Nexus");
  input("username", "observer"); input("password", "fixture-password");
  document.querySelector("form")!.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
  await vi.waitFor(() => expect(document.querySelector<HTMLSelectElement>("select[aria-label='Project scope']")?.value).toBe(expectedProject));
  if (!remoteViewer) expect(document.querySelector<HTMLSelectElement>("select[aria-label='Project scope']")!.options[0].value).toBe("");
}
async function inspectCoordination(): Promise<void> {
  await content("Choose a session");
  expect(document.body.textContent).not.toContain("Original response");
  expect(document.body.textContent).not.toContain("Partial history");
  expect(document.body.textContent).not.toContain("Project discovery is bounded");
  await content("Messages · 7 days");
  const beforeSelection = requests.length;
  pick("Session", "host-id");
  await content("Overlap detected with Cache cleanup");
  await content("Nexus → Cache cleanup");
  await content("Overlap with Cache cleanup ended");
  expect(window.location.search).toContain("session=host-id");
  expect(requests.slice(beforeSelection).map(request => request.body.query?.kind)).toEqual(["coordination_session_timeline"]);
  expect(requests.some(request => request.body.query?.kind === "coordination_session_timeline" && request.body.query.session_id === "host-id")).toBe(true);
}
async function inspectWork(): Promise<void> {
  await navigate("work", "Elapsed time by kind of work");
  expect(document.body.textContent).not.toContain("Search and filters");
  pick("Duration aggregation", "total");
  await vi.waitFor(() => expect(document.querySelector("#summary-bars svg")).not.toBeNull());
  pick("Session", "work-id");
  await vi.waitFor(() => expect(document.querySelectorAll("#work-waterfall .waterfall-node").length).toBe(2));
  await chartClick("work-waterfall", "Router tests");
  await content("Router tests · test.unit · 30s · succeeded");
  await content("Run the router test suite");
  expect(window.location.search).toContain("call=test-id");
  expect(requests.some(({body}) => body.query?.kind === "work_get")).toBe(true);
  window.history.back();
  await vi.waitFor(() => expect(document.querySelector("#work-waterfall")).toBeNull());
  await content("Elapsed time by kind of work");
}
async function inspectProjectScope(): Promise<void> {
  pick("Project scope", "");
  await vi.waitFor(() => expect(requests.at(-1)?.body.project_id).toBeNull());
  pick("Project scope", "fixture-project");
  await vi.waitFor(() => expect(requests.at(-1)?.body.project_id).toBe("fixture-project"));
  await vi.waitFor(() => expect(document.querySelector("nav a[href^='/ui/work']")!.getAttribute("href")).toBe("/ui/work?project=fixture-project"));
}
async function inspectEvals(): Promise<void> {
  await navigate("evals", "Choose an agent");
  pick("Agent", "Router");
  await content("9007199254740993.0000000001");
  expect(document.body.textContent).not.toContain("Caller-owned execution");
  expect(document.querySelectorAll(".metric-grid > .panel")).toHaveLength(1);
  expect(document.body.textContent).toContain("metric-source-git");
}
async function inspectToolsAndSkills(): Promise<void> {
  await navigate("tools", "Code research");
  row("Code research");
  await content("4 runs");
  await vi.waitFor(() => expect(document.querySelectorAll("#commands-0-0 rect").length).toBe(2));
  await navigate("skills", "nexus-work-history");
  row("nexus-work-history");
  await content("Record nested work so sessions can be explained.");
}
async function inspectReports(): Promise<void> {
  await navigate("concerns", "Reported concern encounters");
  [...document.querySelectorAll<HTMLButtonElement>(".subnav button")].find(button => button.textContent === "Problem areas")!.click();
  await content("Source occurrences");
  await chartClick("summary-bars", "Router cache");
  await content("Router cache race");
  expect(window.location.search).toContain("detail=");
  row("Router cache race"); await content("Seen in the router suite");
  document.querySelector<HTMLButtonElement>(".pagination button")!.click();
  await vi.waitFor(() => expect(requests.at(-1)?.body.query).toEqual({ kind: "concern_list", filter: { area_id: "router-area", after: "32" } }));
  await inspectCodeMap();
  await navigate("papercuts", "Slow local fixture");
  row("Slow local fixture"); await content("Hit it again while running the router tests");
  await navigate("sos", "Unexpected live email");
  row("Unexpected live email"); await content("An email arrived with an unexpected attachment type");
  await navigate("memory", "Keep router evidence attributable");
  await content("Level 1 · 2 notes");
  row("Router evidence notes"); await content("Router tests must not share a cache");
}
async function inspectCodeMap(): Promise<void> {
  const tab = [...document.querySelectorAll<HTMLButtonElement>(".subnav button")].find(button => button.textContent === "Code map");
  expect(tab).toBeDefined();
  tab!.click();
  await content("Reported concern encounters");
  expect(document.querySelector("select[aria-label='Time range']")).not.toBeNull();
  pick("Group by", "team");
  await vi.waitFor(() => expect(requests.at(-1)?.body.query).toMatchObject({ kind: "code_map", filter: { group_by: "team" } }));
  await content("Reported concern encounters");
  expect(window.location.search).toContain("detail=");
  pick("Measure", JSON.stringify({kind: "published", producer: "ci", measure: "branch_load"}));
  await vi.waitFor(() => expect(requests.at(-1)?.body.query).toMatchObject({
    kind: "code_map", filter: { group_by: "team", measure: { kind: "published", producer: "ci", measure: "branch_load" } }
  }));
  await content("Branch load");
  pick("Measure", JSON.stringify({kind: "encounters"}));
  await content("Reported concern encounters");
  expect([...document.querySelectorAll("select[aria-label='Group by'] option")].some(option => option.textContent === "team")).toBe(true);
  await chartClick("code-map", "Router cache");
  await vi.waitFor(() => expect(requests.at(-1)?.body.query).toMatchObject({ kind: "code_map", filter: { bucket: "value:cache" } }));
  await chartClick("code-map", "src/router.rs");
  await content("Router cache race");
  expect(document.getElementById("code-map")).toBeNull();
  row("Router cache race");
  await content("Seen in the router suite");
}
function assertReadOnly(): void {
  expect(document.body.querySelectorAll("input[name=password]")).toHaveLength(0);
  expect([...document.querySelectorAll("button")].map(button => button.textContent).join(" ")).not.toMatch(/add note|invalidate|consolidate/i);
  expect(requests.filter(request => request.url.endsWith("/read")).every(request => request.body.query?.kind && request.body.project_id !== undefined)).toBe(true);
  expect(requests.every(request => request.timeout === 20000)).toBe(true);
}

async function inspectNavigation(): Promise<HTMLButtonElement> {
  const links = [...document.querySelectorAll<HTMLAnchorElement>("nav[aria-label='Workspace'] a")];
  expect(links).toHaveLength(15);
  expect(links.every(link => (link.querySelector("svg[aria-hidden='true']")?.childElementCount ?? 0) > 0)).toBe(true);
  expect(links.map(link => link.textContent)).toEqual(["Coordination", "Work history", "Tickets", "Hooks", "Runners", "Pull requests", "Audits", "Evaluations", "Tool intelligence", "Skills", "Application traces", "Code concerns", "Papercuts", "SOS", "Agent memory"]);
  expect(links.find(link => link.getAttribute("aria-current") === "page")?.textContent).toBe("Coordination");
  const menu = document.querySelector<HTMLButtonElement>("button[aria-controls='workspace-navigation']")!;
  expect(menu).not.toBeNull();
  expect(menu.getAttribute("aria-expanded")).toBe("false");
  menu.click();
  await vi.waitFor(() => expect(menu.getAttribute("aria-expanded")).toBe("true"));
  return menu;
}

async function inspectPullRequestRegistry(): Promise<void> {
  const link = document.querySelector<HTMLAnchorElement>("nav a[href^='/ui/pull-requests']");
  expect(link, "PR discovery is a labeled workspace destination").not.toBeNull();
  link!.click();
  await content("November release");
  await content("Release shepherd");
  expect(requests.some(request => request.body.query?.kind === "delivery_list")).toBe(true);
}
async function inspectPullRequestEvidence(): Promise<void> {
  document.querySelector<HTMLAnchorElement>(".delivery-row")!.click();
  await Promise.all(["Staging integration", "development → staging", "Cache implementer", "Each request needs an isolated cache", "November promotion", "Investigate staging regression", "AvailabilityUnknown"].map(content));
  expect(window.location.search).toContain("record=pull_request%3Arelease-pr");
  expect(document.body.textContent).toContain("b".repeat(40));
}
async function inspectCurrentDeliveryOverlaps(): Promise<void> {
  await content("Current claims and overlaps");
  const panel = document.querySelector<HTMLElement>("[aria-label='Current delivery overlaps']")!;
  expect(panel).not.toBeNull();
  expect(panel.textContent).toContain("src/cache.rs");
  expect(panel.textContent).toContain("Cache refresh");
  expect(panel.textContent).toContain("Retry policy");
  expect(panel.textContent).toContain("critical");
  expect(panel.textContent).toContain("Coordination sample is truncated");
  expect(panel.textContent).toContain("src/isolated.rs");
  expect(panel.textContent).toContain("No overlap in the observed coordination window.");
  expect(panel.textContent).not.toMatch(/src\/unrelated.rs|Unrelated editor/);
  expect(panel.querySelector("a[href*='session=live-peer']")?.getAttribute("href")).toContain("project=fixture-project");
  expect(requests.filter(request => request.body.query?.kind === "coordination").at(-1)?.body.project_id).toBe("fixture-project");
}
async function inspectOverlapRefreshFailure(): Promise<void> {
  failedReadKinds.add("coordination");
  try {
    [...document.querySelectorAll<HTMLButtonElement>("button")].find(button => button.textContent === "Refresh")!.click();
    await content("Current overlap refresh failed.");
    const panel = document.querySelector<HTMLElement>("[aria-label='Current delivery overlaps']")!;
    expect(panel.textContent).toContain("Showing the last successful coordination snapshot.");
    expect(panel.textContent).toContain("2026-11-15T16:00:00Z");
    expect(panel.textContent).toContain("critical overlap");
  } finally {
    failedReadKinds.clear();
  }
}
async function inspectOriginalContribution(): Promise<void> {
  document.querySelector<HTMLAnchorElement>(".delivery-related a[href*='contribution']")!.click();
  await Promise.all(["Why this changed", "old 10–12 → new 10–14", "supplied · squash"].map(content));
  expect(document.querySelector(".delivery-detail-grid")?.textContent).not.toContain("Responsibility and observed availability are separate.");
  expect(document.querySelector("a[href^='/ui/work?session=cache-work']")).not.toBeNull();
}
function deliveryTab(caption: string): void {
  const button = [...document.querySelectorAll<HTMLButtonElement>(".subnav button")].find(candidate => candidate.textContent === caption);
  expect(button, `Delivery tab ${caption} is available`).toBeDefined();
  button!.click();
}
async function inspectDeliveryViews(): Promise<void> {
  deliveryTab("Rollouts");
  await content("November promotion");
  expect(window.location.search, "A list tab clears the previous record deep link").not.toContain("record=");
  expect(requests.filter(request => request.body.query?.kind === "delivery_list").at(-1)?.body.query?.filter?.kind).toBe("rollout");
  deliveryTab("Remediation");
  await content("Investigate staging regression");
}
function assertDeliveryReadOnly(): void {
  expect([...document.querySelectorAll("button")].map(button => button.textContent).join(" ")).not.toMatch(/assign|deploy|merge|send|resume/i);
  const reads = requests.filter(request => request.body.query?.kind.startsWith("delivery_"));
  expect(reads.every(request => ["delivery_list", "delivery_get", "delivery_watches"].includes(request.body.query!.kind))).toBe(true);
}

it("filters application skill usage and drills into the matching calls", async () => {
  window.history.replaceState(null, "", "/ui/skills");
  await loginProgram();
  await content("nexus-work-history");
  document.querySelector<HTMLAnchorElement>("a[href*='/ui/traces'][href*='view=skill']")!.click();
  await content("classify-mail");
  await content("trace batch awaits processing");
  pick("Application", "dispatch");
  await expectTraceUsageFilter({ application_id: "dispatch" });
  await content("classify-mail");
  pick("Environment", "production");
  await expectTraceUsageFilter({ environment: "production" });
  await content("classify-mail");
  pick("Agent", "mail-ingest");
  await expectTraceUsageFilter({
    application_id: "dispatch", environment: "production", agent_id: "mail-ingest", kind: "skill",
  });
  document.querySelector<HTMLAnchorElement>("a[href*='name=classify-mail']")!.click();
  await content("Failed");
  expect(requests.filter(request => request.body.query?.kind === "trace_calls").at(-1)?.body.query).toMatchObject({ filter: { version: { kind: "unversioned" } } });
  await signOutOfFixture();
});

it("opens a pending or available SOS trace at the linked event", async () => {
  browserTraceContent = true;
  window.history.replaceState(null, "", "/ui/sos?project=fixture-project");
  await loginProgram();
  await content("Unexpected live email");
  row("Unexpected live email");
  await content("Open trace");
  document.querySelector<HTMLAnchorElement>("a[href*='event=event-pending']")!.click();
  await content("The linked event is unavailable");
  window.history.back();
  await content("Unexpected live email");
  row("Unexpected live email");
  await content("Open trace");
  document.querySelector<HTMLAnchorElement>("a[href*='event=event-2']")!.click();
  await content("classify-mail");
  expect(requests.filter(request => request.body.query?.kind === "trace_get").at(-1)?.body.query).toMatchObject({ application_id: "dispatch", trace_id: "conversation-1", event_id: "event-2" });
  expect(document.body.textContent).not.toContain("restricted trace body");
  expect(document.querySelector(".trace-invocation")?.hasAttribute("open")).toBe(true);
  [...document.querySelectorAll("button")].find(button => button.textContent === "Show captured content")!.click();
  await content("restricted trace body");
  browserTraceContent = false;
  await signOutOfFixture();
});

async function expectTraceUsageFilter(filter: Record<string, string>): Promise<void> {
  await vi.waitFor(() => {
    const latest = requests.findLast(request => request.body.query?.kind === "trace_usage");
    expect(latest?.body.query?.filter).toMatchObject(filter);
  });
}

async function signOutOfFixture(): Promise<void> {
  [...document.querySelectorAll<HTMLButtonElement>("button")].find(button => button.textContent === "Sign out")!.click();
  await content("Welcome to Nexus");
  vi.unstubAllGlobals();
}

it("discovers PR shepherds and reads rollout evidence without exposing delivery actions", async () => {
  window.history.replaceState(null, "", "/ui/coordination");
  await loginProgram();
  await inspectPullRequestRegistry();
  pick("Time range", "30d");
  await vi.waitFor(() => expect(document.querySelector(".delivery-row")?.getAttribute("href")).toContain("range=30d"));
  await inspectPullRequestEvidence();
  await inspectCurrentDeliveryOverlaps();
  await inspectOverlapRefreshFailure();
  await inspectOriginalContribution();
  expect(window.location.search).toContain("range=30d");
  await inspectDeliveryViews();
  assertDeliveryReadOnly();
  [...document.querySelectorAll<HTMLButtonElement>("button")].find(button => button.textContent === "Sign out")!.click();
  await content("Welcome to Nexus");
  vi.unstubAllGlobals();
});

it("runs the actual Elm login, navigation, pickers, inline evidence and exact eval values through read-only HTTP", async () => {
  window.history.replaceState(null, "", "/ui/coordination");
  await loginProgram();
  const menu = await inspectNavigation();
  await inspectCoordination();
  await inspectProjectScope();
  await inspectWork();
  expect(menu.getAttribute("aria-expanded")).toBe("false");
  await inspectEvals();
  await inspectToolsAndSkills();
  await inspectReports();
  assertReadOnly();
  [...document.querySelectorAll<HTMLButtonElement>("button")].find(button => button.textContent === "Sign out")!.click();
  await content("Welcome to Nexus");
  expect(requests.at(-1)?.url).toBe("/ui/api/logout");
  expect(requests.at(-1)?.timeout).toBe(20000);
  vi.unstubAllGlobals();
});

it("reads project-scoped runner inventory with an expandable identity and a cursor", async () => {
  window.history.replaceState(null, "", "/ui/runners?project=fixture-project");
  await loginProgram();
  await content("Integration runner");
  await content("Draining");
  expect(requests.findLast(request => request.body.query?.kind === "runner_inventory")?.body.project_id)
    .toBe("fixture-project");
  const row = document.querySelector<HTMLDetailsElement>(".runner-list details")!;
  expect(row.textContent).toContain("Active attempt in this project");
  expect(row.textContent).toContain("verify-dependencies");
  expect(row.textContent).toContain("Policy revision");
  expect(row.querySelector("a[href*='runner_id=']")?.getAttribute("href"))
    .toContain("project=fixture-project&runner_id=1a08944b-1678-461e-a1be-7c225e1b2322");
  expect(row.open).toBe(false);
  row.querySelector("summary")!.dispatchEvent(new MouseEvent("click", { bubbles: true }));
  expect(row.open).toBe(true);
  expect(row.querySelector("code")?.textContent).toBe("1a08944b-1678-461e-a1be-7c225e1b2322");
  document.querySelector<HTMLButtonElement>(".pagination button")!.click();
  await content("Build queue worker");
  expect(requests.findLast(request => request.body.query?.kind === "runner_inventory")?.body.query?.after)
    .toBe("1a08944b-1678-461e-a1be-7c225e1b2322");
  expect(document.querySelector(".runner-list")?.querySelector("button,input")).toBeNull();
  await signOutOfFixture();
});

it("opens hook receipts and opted-in attempt logs from the project history", async () => {
  window.history.replaceState(null, "", "/ui/hooks?project=fixture-project");
  browserExecutionContent = true;
  try {
    await checkHookNavigation({ loginProgram, input, content, assertReadOnly, signOutOfFixture, requests });
  } finally {
    browserExecutionContent = false;
  }
});

it("finds old ticket entries, opens their history, and follows audit backlinks", () =>
  checkTicketNavigation({ loginProgram, navigate, input, content, signOutOfFixture, requests }));

it("shows an overdue ticket's original firing and links to its project-scoped history", () =>
  checkTicketFiring({ loginProgram, input, content, assertReadOnly, signOutOfFixture, requests }));

function readCount(kind: string): number {
  return requests.filter(request => request.body.query?.kind === kind).length;
}
async function pollingTick(kind: string): Promise<void> {
  const before = readCount(kind);
  await vi.advanceTimersByTimeAsync(configuredInterval);
  await vi.waitFor(() => expect(readCount(kind)).toBe(before + 1));
}

it("honors configured refresh cadence after direct Work login and retains it across navigation", async () => {
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  const intervals = vi.spyOn(globalThis, "setInterval");
  configuredInterval = 750;
  requests.length = 0; completions.length = 0;
  window.history.replaceState(null, "", "/ui/work");
  try {
    await loginProgram();
    await vi.waitFor(() => expect(intervals).toHaveBeenCalledWith(expect.any(Function), 750));
    await pollingTick("work_dashboard");
    await navigate("evals", "Choose an agent");
    await pollingTick("eval_dashboard");
    [...document.querySelectorAll<HTMLButtonElement>("button")].find(button => button.textContent === "Sign out")!.click();
    await content("Welcome to Nexus");
    const beforeLogout = requests.length;
    await vi.advanceTimersByTimeAsync(1500);
    expect(requests.length).toBe(beforeLogout);
  } finally {
    configuredInterval = 30000;
    vi.restoreAllMocks(); vi.useRealTimers(); vi.unstubAllGlobals();
  }
});

async function switchRemoteProject(): Promise<void> {
  const scope = document.querySelector<HTMLSelectElement>("select[aria-label='Project scope']")!;
  expect([...scope.options].some(option => option.value === "")).toBe(false);
  expect(requests.filter(request => ["coordination_summary", "work_dashboard"].includes(request.body.query?.kind ?? "")).every(request => request.body.project_id === "remote-project-a")).toBe(true);
  scope.value = "fixture-project"; scope.dispatchEvent(new Event("input", { bubbles: true }));
  await vi.waitFor(() => expect(requests.at(-1)?.body.project_id).toBe("fixture-project"));
  await content("Elapsed time by kind of work");
  await pollingTick("work_dashboard");
  expect(requests.at(-1)?.body.project_id).toBe("fixture-project");
}

it("keeps native remote reads honestly scoped to the configured project and later selection", async () => {
  vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
  const intervals = vi.spyOn(globalThis, "setInterval");
  configuredInterval = 900;
  remoteViewer = { default_project_id: "remote-project-a", global_project_reads: false };
  requests.length = 0; completions.length = 0;
  window.history.replaceState(null, "", "/ui/work");
  try {
    await loginProgram("remote-project-a");
    await vi.waitFor(() => expect(intervals).toHaveBeenCalledWith(expect.any(Function), 900));
    await switchRemoteProject();
    [...document.querySelectorAll<HTMLButtonElement>("button")].find(button => button.textContent === "Sign out")!.click();
    await content("Welcome to Nexus");
  } finally {
    remoteViewer = null; configuredInterval = 30000;
    vi.restoreAllMocks(); vi.useRealTimers(); vi.unstubAllGlobals();
  }
});

const auditFilter = { control_key: "review", version: 1, from: "2026-11-01T00:00:00Z", until: "2026-12-01T00:00:00Z" };

async function inspectAuditHistoryNavigation(): Promise<void> {
  const detailUrl = new URL(window.location.href);
  expect(detailUrl.searchParams.get("run")).toBe("review-findings");
  expect(detailUrl.searchParams.get("cutoff")).toBe("12");
  window.history.back();
  await content("2 recorded executions · Coverage unknown");
  expect(requests.at(-1)?.body.query).toMatchObject({ kind: "audit_list", filter: auditFilter });
  window.history.forward();
  await content("Independent reviewer");
  expect(requests.at(-1)?.body.query).toMatchObject({ kind: "audit_get", run_id: "review-findings", cutoff: 12 });
}

it("filters audit executions, drills from a result bar, and reads a verified disposition", async () => {
  window.history.replaceState(null, "", "/ui/audits?project=fixture-project");
  await loginProgram();
  await content("2 recorded executions · Coverage unknown");
  input("audit-control", "review");
  input("audit-version", "1");
  input("audit-from", "2026-11-01");
  input("audit-until", "2026-12-01");
  document.querySelector(".audit-filters")!.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
  await vi.waitFor(() => expect(requests.at(-1)?.body.query).toMatchObject({
    kind: "audit_list",
    filter: auditFilter,
  }));
  await chartClick("audit-results", "Changes requested");
  await content("Executions in selected bar");
  expect(document.querySelectorAll(".audit-run")).toHaveLength(1);
  row("review-findings");
  await content("Independent reviewer");
  expect(document.body.textContent).toContain("Inspect the fix");
  expect(document.body.textContent).toContain("Run both review passes");
  expect(requests.at(-1)?.body.query).toMatchObject({ kind: "audit_get", run_id: "review-findings", cutoff: 12 });
  expect(document.body.textContent).toContain("Original review recommendation");
  await inspectAuditHistoryNavigation();
  [...document.querySelectorAll<HTMLButtonElement>("button")].find(button => button.textContent === "Sign out")!.click();
  await content("Welcome to Nexus");
  vi.unstubAllGlobals();
});

it("sends Work history time presets to the server and restores a linked range", async () => {
  window.history.replaceState({}, "", "/ui/work?project=fixture-project&range=14d");
  await loginProgram();
  const waitForRange = (range: string) => vi.waitFor(() =>
    expect(requests.some(({body}) => body.query?.kind === "work_dashboard" && body.query.range === range)).toBe(true));
  await waitForRange("14d");
  pick("Time range", "1d");
  await vi.waitFor(() => expect(window.location.search).toContain("range=1d"));
  await waitForRange("1d");
  await signOutOfFixture();
});


it("pairs recorded trace invocations and leaves unobserved finishes unknown", async () => {
  window.history.replaceState(null, "", "/ui/traces?project=fixture-project&app=dispatch&env=production&trace=conversation-1");
  await loginProgram();
  await content("Execution flow");
  expect(document.querySelectorAll(".trace-invocation")).toHaveLength(3);
  const tool = [...document.querySelectorAll(".trace-invocation")].find(item => item.textContent?.includes("search-mail"))!;
  expect(tool.textContent).toContain("Succeeded");
  expect(tool.textContent).toContain("25 ms");
  expect(tool.textContent).toContain("commit-abc123");
  expect(tool.textContent).toContain("Parent model-start");
  expect(document.body.textContent).toContain("Finish not observed on loaded pages");
  expect(document.body.textContent).not.toContain("restricted trace body");
  expect(requests.filter(request => request.body.query?.kind === "trace_get").at(-1)?.body.query?.include_payload).not.toBe(true);
  await signOutOfFixture();
});

it("separates completed delivery records from open observations", async () => {
  window.history.replaceState(null, "", "/ui/pull-requests?project=fixture-project");
  await loginProgram();
  await content("November release");
  await content("Completed records on this page (1)");
  expect(document.querySelector(".delivery-current")?.textContent).toContain("November release");
  expect(document.querySelector(".delivery-current")?.textContent).not.toContain("Earlier release");
  expect(document.querySelector(".delivery-history")?.textContent).toContain("Earlier release");
  expect(document.body.textContent).toContain("Latest provider observation");
  await signOutOfFixture();
});

it("keeps specialized audit filters in a disclosure", async () => {
  window.history.replaceState(null, "", "/ui/audits?project=fixture-project");
  await loginProgram();
  await content("Advanced filters");
  expect(document.querySelector(".audit-advanced")?.hasAttribute("open")).toBe(false);
  await signOutOfFixture();
});


it("loads a selected Work call from its URL and refreshes its evidence", async () => {
  window.history.replaceState(null, "", "/ui/work?project=fixture-project&range=14d&session=work-id&call=test-id");
  await loginProgram();
  await content("Run the router test suite");
  const before = readCount("work_get");
  [...document.querySelectorAll<HTMLButtonElement>("button")].find(button => button.textContent === "Refresh")!.click();
  await vi.waitFor(() => expect(readCount("work_get")).toBe(before + 1));
  await content("Run the router test suite");
  expect(window.location.search).toContain("call=test-id");
  await signOutOfFixture();
});

it("restores a concern bucket and its time range from its URL", async () => {
  const detail = encodeURIComponent(JSON.stringify({kind:"code_map", filter:{group_by:"team", bucket:"value:cache", measure:{kind:"encounters"}}}));
  window.history.replaceState(null, "", `/ui/concerns?project=fixture-project&range=30d&detail=${detail}`);
  await loginProgram();
  await content("src/router.rs");
  expect(requests.filter(request => request.body.query?.kind === "code_map").at(-1)?.body.query).toMatchObject({range:"30d", filter:{bucket:"value:cache"}});
  await signOutOfFixture();
});
