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
  await content("Papercut subscriptions");
  await content("HTTP Message Signatures Ed25519");
  expect(document.querySelector(".hook-definition-list")?.textContent).toContain("Disabled");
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
