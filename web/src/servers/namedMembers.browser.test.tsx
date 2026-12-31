// Who a draft can mean while the member list is on its way (GEL-1054).
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, expect, it, vi } from "vitest";
import { render } from "vitest-browser-react";

import { signIn } from "../auth/session.testing.ts";
import { toWire } from "../messages/mentions.ts";
import { fakeMember, fakeServerDetail } from "./fixtures.testing.ts";
import { useMentionMembers } from "./namedMembers.ts";
import type { ServerDetail } from "./types.ts";

const MIA = "11111111-1111-4111-8111-111111111111";
const DRAFT = "Danke @Mia Berg, auch an @Tom. mia@example.org";
const server = fakeServerDetail({
  id: "s1",
  name: "Spieleabend",
  owner_id: "ada",
  members: [fakeMember("ada", "Ada")],
});
const partial: ServerDetail = { ...server, members_left_out: true };

function Probe({ server }: { server: ServerDetail }) {
  const { members, lookUp } = useMentionMembers(server);
  const { named } = members;
  return (
    <>
      <button type="button" onClick={() => lookUp(DRAFT)}>
        Fragen
      </button>
      <p>{toWire(DRAFT, members)}</p>
      <p>{named?.text === DRAFT ? `Antwort: ${named.memberCount}` : "Offen"}</p>
    </>
  );
}
const open = (server: ServerDetail) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <Probe server={server} />
    </QueryClientProvider>,
  );

beforeEach(() => {
  signIn("ada", "Ada");
});

it("finds the people of a draft in one question", async () => {
  const fetched = vi.spyOn(globalThis, "fetch").mockImplementation(() =>
    Promise.resolve(
      Response.json({
        members: [fakeMember("ada", "Ada"), fakeMember(MIA, "Mia Berg")],
        member_count: 9001,
      }),
    ),
  );
  const screen = await open(partial);
  await expect.element(screen.getByText("Offen")).toBeVisible();
  expect(fetched).not.toHaveBeenCalled();
  await screen.getByRole("button", { name: "Fragen" }).click();
  await expect.element(screen.getByText("Antwort: 9001")).toBeVisible();
  await expect
    .element(screen.getByText(`Danke <@${MIA}>, auch an @Tom. mia@example.org`))
    .toBeVisible();
  expect(fetched).toHaveBeenCalledOnce();
  const [path, init] = fetched.mock.calls[0]!;
  expect(path).toBe("/api/servers/s1/members/named");
  expect(JSON.parse(String(init!.body))).toEqual({
    texts: ["Mia Berg, auch an @Tom. mia@example.org", "Tom. mia@example.org"],
  });
});

it("says when there is no answer, as from a server without the question", async () => {
  vi.spyOn(globalThis, "fetch").mockImplementation(() =>
    Promise.resolve(Response.json({ error: "not_found" }, { status: 404 })),
  );
  const screen = await open(partial);
  await screen.getByRole("button", { name: "Fragen" }).click();
  await expect
    .element(screen.getByText("Antwort: null"), { timeout: 5_000 })
    .toBeVisible();
});

it("asks nothing once everybody is there", async () => {
  const fetched = vi.spyOn(globalThis, "fetch");
  const screen = await open(server);
  await screen.getByRole("button", { name: "Fragen" }).click();
  await expect.element(screen.getByText("Offen")).toBeVisible();
  expect(fetched).not.toHaveBeenCalled();
});
