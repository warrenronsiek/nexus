// @feature tickets
// @feature observability-ui
// @spec docs/features/tickets.md
// @spec docs/features/observability-ui.md
// @boundary ticket-browser-fixture: supply typed request inputs and synthetic browser responses to the Elm integration test.

import { expect, vi } from "vitest";

type Query = { run_id?: string; target?: { kind: string; id?: string } };

export function ticketReaders(fixture: (name: string) => string): Readonly<Record<string, (query: Query) => string>> {
  const response = (kind: string) => () => fixture(kind);
  return {
    ticket_search: response("ticket_search"),
    ticket_get: response("ticket_get"),
    ticket_backlinks: query => query.target?.kind === "audit_run" && query.target.id === "run-1"
      ? fixture("ticket_backlinks")
      : JSON.stringify({ ok: true, kind: "backlinks", items: [], next_cursor: null }),
    audit_get: query => auditFixture(fixture, query.run_id),
    eval_get: () => JSON.stringify({
      ok: true, action: "detailed",
      record: {
        id: "eval-router", title: "Parallel router evaluation", occurred_at: "2026-01-04T10:02:00Z",
        body: { kind: "run", summary: "Two attempts used the same job identity." },
      },
    }),
  };
}

function auditFixture(fixture: (name: string) => string, runId?: string): string {
  const detail = JSON.parse(fixture("audit_get"));
  if (runId === "run-1") {
    const run = detail.records[0].input.event.run;
    run.subject = { kind: "ticket", ticket_id: "ticket-router", entry_id: "entry-match" };
    run.result.evidence = [{ kind: "ticket", ticket_id: "ticket-router", description: "Request summary" }];
  }
  return JSON.stringify(detail);
}


type TicketTest = {
  loginProgram(): Promise<void>;
  navigate(screen: string, expected: string): Promise<void>;
  input(name: string, value: string): void;
  content(value: string): Promise<void>;
  signOutOfFixture(): Promise<void>;
  requests: readonly { body: { query?: Query & { kind: string } } }[];
};

export async function checkTicketNavigation(setup: TicketTest): Promise<void> {
  window.history.replaceState(null, "", "/ui/coordination");
  await setup.loginProgram();
  await setup.navigate("tickets", "Avoid duplicate router jobs");
  setup.input("ticket-query", "unique search phrase");
  document.querySelector<HTMLFormElement>('form[aria-label="Ticket search"]')!.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
  await vi.waitFor(() => expect(setup.requests.findLast(({body}) => body.query?.kind === "ticket_search")?.body.query).toMatchObject({ filter: { query: "unique search phrase" } }));
  expect(window.location.search).toContain("q=unique%20search%20phrase");
  document.querySelector<HTMLAnchorElement>('a[href*="entry=entry-match"]')!.click();
  await setup.content("Verify concurrent retries before rollout.");
  await setup.content("Merged the PR.");
  expect(window.location.search).toContain("ticket=ticket-router");
  expect(window.location.search).toContain("entry=entry-match");
  expect(document.querySelector("#ticket-entry-entry-match")?.textContent).toContain("unique search phrase");
  expect(document.querySelectorAll(".ticket-history > li")).toHaveLength(2);
  await setup.content("Additional links were recorded. Search by linked record to find them.");
  await inspectLinkedWorkAndEvaluation(setup);
  await inspectLinkedAudit(setup.content);
  await setup.signOutOfFixture();
}

async function inspectLinkedWorkAndEvaluation(setup: TicketTest): Promise<void> {
  document.querySelector<HTMLAnchorElement>('a[href*="activity=test-id"]')!.click();
  await setup.content("Run the router test suite");
  await vi.waitFor(() => expect(setup.requests.findLast(({body}) => body.query?.kind === "ticket_backlinks")?.body.query?.target).toEqual({
    kind: "work",
    subject: {scope: "activity", id: "test-id"},
  }));
  window.history.back();
  await setup.content("Merged the PR.");
  document.querySelector<HTMLAnchorElement>('a[href*="record=eval-router"]')!.click();
  await setup.content("Parallel router evaluation");
  window.history.back();
  await setup.content("Merged the PR.");
}

async function inspectLinkedAudit(content: TicketTest["content"]): Promise<void> {
  document.querySelector<HTMLAnchorElement>('a[href*="run=run-1"]')!.click();
  await content("Linked tickets");
  expect(document.querySelector('.audit-history a[href*="ticket=ticket-router"][href*="entry=entry-match"]')?.textContent).toContain("Ticket");
  expect(document.querySelector('.audit-history .audit-nested a[href*="ticket=ticket-router"]')?.parentElement?.textContent).toContain("Request summary");
  const backlink = document.querySelector<HTMLAnchorElement>('.ticket-backlinks a[href*="ticket=ticket-router"][href*="entry=entry-match"]');
  expect(backlink).not.toBeNull();
  backlink!.click();
  await content("Merged the PR.");
}
