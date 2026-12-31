// @feature hooks
// @spec docs/features/hooks.md
// @feature observability-ui
// @spec docs/features/observability-ui.md
import { expect, vi } from "vitest";

interface HookFixture {
  loginProgram: () => Promise<void>;
  input: (name: string, value: string) => void;
  content: (value: string) => Promise<void>;
  assertReadOnly: () => void;
  signOutOfFixture: () => Promise<void>;
  requests: ReadonlyArray<{ body: { query?: { kind: string; filter?: unknown } } }>;
}

const ticketRun = "2352790f-944d-4700-9333-d18c726641e8";

export function hookReaders(fixture: (name: string) => string) {
  return {
    execution_run: (query: { run_id?: string }) =>
      fixture(query.run_id === ticketRun ? "execution_run_ticket" : "execution_run"),
  };
}

export async function checkTicketFiring({ loginProgram, content, assertReadOnly, signOutOfFixture }: HookFixture): Promise<void> {
  window.history.replaceState(null, "", `/ui/hooks?project=fixture-project&run=${ticketRun}`);
  await loginProgram();
  await content("Original internal firing");
  const receipt = document.querySelector(".hook-run-body section")!;
  expect(receipt.textContent).toContain("After 7 days");
  expect(receipt.textContent).toContain("Elapsed7 days");
  expect(receipt.textContent).toContain("original-ticket-revision");
  expect(receipt.textContent).toContain("trigger-ticket-opened");
  expect(receipt.textContent).not.toContain("Papercut");
  const ticket = receipt.querySelector<HTMLAnchorElement>("a")!;
  expect(ticket.getAttribute("href")).toBe("/ui/tickets?project=fixture-project&ticket=ticket-overdue");
  assertReadOnly();
  await signOutOfFixture();
}

export async function checkHookNavigation({ loginProgram, input, content, assertReadOnly, signOutOfFixture, requests }: HookFixture): Promise<void> {
  await loginProgram();
  await content("papercut.upvote_count_changed");
  await checkDefinitions(content, requests);
  input("hook", "dependency-validation");
  document.querySelector<HTMLFormElement>(".hook-filters")!.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
  await vi.waitFor(() => expect(requests.findLast(request => request.body.query?.kind === "execution_runs")?.body.query?.filter).toMatchObject({ hook: "dependency-validation" }));
  const run = document.querySelector<HTMLAnchorElement>(".hook-run-list a")!;
  expect(run.getAttribute("href")).toContain("/ui/hooks?project=fixture-project&run=");
  run.click();
  await content("Process succeeded");
  await content("Structured result");
  await content("Original papercut firing");
  await content("Delivery evidence");
  assertDeliveryLink();
  assertTimeline();
  assertWorkLink();
  expect(document.querySelector(".hook-run a[href*='fixture-papercut']")?.getAttribute("href")).toContain("/ui/papercuts?project=fixture-project");
  expect(document.querySelector(".hook-run dl")?.textContent).toContain("Event fingerprint");
  expect(document.querySelector(".hook-run a[href*='d32e4549-c211-4d6f-96f3-cc63e887ddf3']")).not.toBeNull();
  [...document.querySelectorAll<HTMLButtonElement>("button")].find(button => button.textContent === "View retained logs")!.click();
  await content("retained fixture output");
  const latest = requests.findLast(request => request.body.query?.kind === "execution_logs");
  expect(latest?.body).toMatchObject({ project_id: "fixture-project", query: { attempt_id: "56dea815-4f0c-405e-b41c-28f8469be007" } });
  assertReadOnly();
  await signOutOfFixture();
}

async function checkDefinitions(content: HookFixture["content"], requests: HookFixture["requests"]): Promise<void> {
  document.querySelector<HTMLAnchorElement>(".hook-navigation a[href*='view=definitions']")!.click();
  await content("Internal subscriptions");
  await content("HTTP Message Signatures Ed25519");
  const definitions = document.querySelector(".hook-definition-list")!;
  expect(definitions.textContent).toContain("Disabled");
  expect(definitions.textContent).toContain("Papercut upvote crossing");
  expect(definitions.textContent).toContain("After 7 days");
  expect(definitions.textContent).toContain("Report count exceeds 10");
  expect(definitions.textContent).toContain("Once per subject");
  expect(definitions.textContent).toContain("Per event");
  expect(definitions.textContent).toContain("resolution");
  expect(requests.findLast(request => request.body.query?.kind === "hook_subscriptions")?.body).toMatchObject({ project_id: "fixture-project" });
  document.querySelector<HTMLAnchorElement>(".hook-definition-list a")!.click();
  await content("papercut.upvote_count_changed");
}

function assertTimeline(): void {
  const timeline = document.querySelector<HTMLDetailsElement>(".hook-timeline")!;
  expect(timeline.querySelector("summary")?.textContent).toBe("Recorded transitions");
  expect([...timeline.querySelectorAll("li")].map(row => row.textContent)).toEqual([
    expect.stringContaining("Accepted"),
    expect.stringContaining("Queued"),
    expect.stringContaining("Process succeeded"),
  ]);
}

function assertWorkLink(): void {
  const work = document.querySelector<HTMLAnchorElement>(".hook-run a[href*='hook-verification-work']")!;
  expect(work.getAttribute("href")).toContain("/ui/work?project=fixture-project");
  expect(work.textContent).toContain("hook-verification-work");
}

function assertDeliveryLink(): void {
  const delivery = document.querySelector<HTMLAnchorElement>(".hook-delivery a")!;
  expect(delivery.textContent).toContain("Failed");
  expect(delivery.getAttribute("href")).toContain("project=fixture-project");
  expect(delivery.getAttribute("href")).toContain("fixture-staging-deployment");
}
