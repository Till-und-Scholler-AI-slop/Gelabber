import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { page } from "vitest/browser";
import { render } from "vitest-browser-react";

import { useSession } from "../auth/store.ts";
import type { User } from "../auth/types.ts";
import { usePendingMessages } from "../messages/pending.ts";
import { builtinTheme } from "./presets.ts";
import { SendThemeDialog } from "./SendThemeDialog.tsx";
import { themeIn } from "./themeFile.ts";

beforeEach(() => {
  useSession.setState({
    status: "authenticated",
    user: { id: "u1", name: "Ada" } as User,
  });
  vi.stubGlobal("fetch", async (input: RequestInfo | URL) => {
    const { pathname } = new URL(String(input), location.href);
    if (pathname === "/api/dms")
      return Response.json([
        {
          id: "dm-Mia",
          kind: "dm",
          created_at: "2026-09-13T00:00:00Z",
          peer: { id: "u-Mia", name: "Mia", avatar_url: null },
        },
      ]);
    // The upload itself never answers: what goes out is asked for below.
    if (pathname.includes("attachments")) return new Promise(() => {});
    return Response.json([]);
  });
});
afterEach(() => {
  vi.unstubAllGlobals();
  useSession.setState({ status: "unknown", user: null });
});

it("sends the theme as a file with its name to the conversation picked", async () => {
  const onClose = vi.fn();
  const theme = { ...builtinTheme("nord"), id: "custom-x", name: "Für @here" };
  await render(
    <QueryClientProvider client={new QueryClient()}>
      <SendThemeDialog theme={theme} onClose={onClose} />
    </QueryClientProvider>,
  );
  await page.getByRole("option", { name: /Mia/ }).click();
  expect(onClose).toHaveBeenCalledOnce();
  const attempts = () => Object.values(usePendingMessages.getState().attempts);
  await expect.poll(attempts).toHaveLength(1);
  const [{ channelId, content, files }] = attempts();
  expect(channelId).toBe("dm-Mia");
  // Reads the same, and calls nobody.
  expect(content).toBe("Für @\u200bhere");
  expect(files.map((file) => file.name)).toEqual([
    "Für-here.gelabber-theme.json",
  ]);
  expect(themeIn(await files[0].text())).toMatchObject({
    name: theme.name,
    colors: theme.colors,
  });
});
