// What the chat checks share: signing in through the page, a second channel
// that the member joins, and what a channel has unread.
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { api } from "./harness.mjs";
import { register } from "../page-flows.mjs";

/** Fills in the open register page, or with `known` the login page. */
export async function signIn(who, label, known) {
  const { page } = who;
  if (known) {
    await page.getByLabel("E-Mail-Adresse").fill(who.email);
    await page.getByLabel("Passwort", { exact: true }).fill(who.password);
    await page.getByRole("button", { name: "Anmelden", exact: true }).click();
    await page.waitForURL((url) => !/(login|register)$/.test(url.pathname));
  } else {
    await register(page, {
      name: `Chat ${label}`,
      username: `chat.${randomBytes(6).toString("hex")}`,
      email: who.email,
      password: who.password,
    });
  }
  who.id = (await api(who, "/auth/session")).body.user.id;
}

export const channelState = async (who, id) =>
  (await api(who, "/messages/unread")).body.find(
    (row) => row.channel_id === id,
  );

/** Adds the channel draft-room and lets `member` join; gives its id. */
export async function joinSecondChannel(owner, member, server) {
  const second = (
    await api(owner, `/servers/${server}/channels`, "POST", {
      name: "draft-room",
      kind: "text",
    })
  ).body.id;
  const invite = (await api(owner, `/servers/${server}/invites`, "POST", {}))
    .body.code;
  assert.equal(
    (await api(member, `/invites/${invite}/join`, "POST")).status,
    200,
  );
  return second;
}
