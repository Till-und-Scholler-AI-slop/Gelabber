import { vi } from "vitest";

export type Request = { method: string; path: string; body: unknown };

/** Answers `fetch` with the fixture's `answer` and keeps each request. */
export function stubRequests(fixture: {
  requests: Request[];
  answer: (request: Request) => Response;
}): void {
  fixture.requests = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init: RequestInit = {}) => {
      const request = {
        method: init.method ?? "GET",
        path: new URL(String(input), location.origin).pathname,
        body: typeof init.body === "string" ? JSON.parse(init.body) : null,
      };
      fixture.requests.push(request);
      return fixture.answer(request);
    }),
  );
}
