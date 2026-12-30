/* global URL */
// The ways through the app that several checks take: an account, a server,
// its invite link and its channels, each as someone does it on the page.

/** Fills in both steps of the open register page and waits for the app. */
export async function register(page, { name, username, email, password }) {
  await page.getByLabel("E-Mail-Adresse").fill(email);
  await page.getByLabel("Passwort", { exact: true }).fill(password);
  await page.getByRole("button", { name: "Weiter", exact: true }).click();
  await page.getByLabel("Name", { exact: true }).fill(name);
  await page.getByLabel("Benutzername").fill(username);
  await page
    .getByRole("button", { name: "Konto anlegen", exact: true })
    .click();
  await page.waitForURL((url) => !/(login|register)$/.test(url.pathname));
}

/** Creates a server with #allgemein and a voice channel from the rail's "+",
 * which joins no call, and gives its id once its overview is open. */
export async function createServer(page, name) {
  await page
    .getByRole("button", { name: "Server hinzufügen", exact: true })
    .click();
  await page
    .getByRole("dialog", { name: "Server hinzufügen" })
    .getByRole("button", { name: "Server erstellen", exact: true })
    .click();
  const dialog = page.getByRole("dialog", { name: "Server erstellen" });
  await dialog.getByLabel("Name", { exact: true }).fill(name);
  await dialog.getByRole("radio", { name: "Leer", exact: true }).click();
  await dialog.getByRole("button", { name: "Erstellen", exact: true }).click();
  await page.waitForURL(/\/s\/[^/]+$/);
  return new URL(page.url()).pathname.split("/")[2];
}

/** Opens the menu under the server's name and gives it. */
export async function openServerMenu(page) {
  await page.locator("button.server-sidebar-menu-button").click();
  return page.getByRole("menu").first();
}

/** Opens "Kanal erstellen" from the server's menu and gives the dialog. */
export async function openNewChannel(page) {
  const menu = await openServerMenu(page);
  await menu.getByRole("menuitem", { name: "Neu", exact: true }).click();
  await page.getByRole("menuitem", { name: "Kanal", exact: true }).click();
  return page.getByRole("dialog", { name: "Kanal erstellen", exact: true });
}

/** Opens the invite dialog from the server's menu, where a link is made at
 * once, and gives the dialog. */
export async function openInvite(page) {
  const menu = await openServerMenu(page);
  await menu
    .getByRole("menuitem", { name: "Leute einladen", exact: true })
    .click();
  return page.getByRole("dialog", { name: /einladen$/ });
}

/** The button that enters the open voice channel's call, in the bar under
 * its stage: "Beitreten", or "Hierher wechseln" from another call. */
export const joinButton = (page) =>
  page
    .locator(".voice-join-bar")
    .getByRole("button", { name: /^(Beitreten|Hierher wechseln)$/ });

/** The menu of the call bar's "Live gehen": what a Live carries, and while
 * live who watches and "Live beenden". */
export async function openLiveMenu(page) {
  const live = page
    .getByRole("button", { name: "Live gehen", exact: true })
    .first();
  // Not live, the press itself starts one, and the menu is the angle's.
  const starts = (await live.getAttribute("aria-haspopup")) === null;
  await (
    starts
      ? page.getByRole("button", { name: "Live-Einstellungen", exact: true })
      : live
  ).click();
  return page.getByRole("dialog", { name: "Live-Einstellungen", exact: true });
}

/** Ends the own Live from its menu. */
export async function endLive(page) {
  const menu = await openLiveMenu(page);
  await menu
    .getByRole("menuitem", { name: "Live beenden", exact: true })
    .click();
}
