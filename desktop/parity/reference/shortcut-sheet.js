// Strg+Umschalt+S in the shortcut sheet, before "Diese Übersicht": the
// desktop app's own key for "Instanz wechseln …", which the web client does
// not bind (desktop/ui/src/screens/shell/overlays/shortcut_sheet.rs). The
// reference of the parity scenes with `desktop` (web/scripts/parity/shots.mjs).
(() => {
  if (window.top !== window) return;
  const label = () =>
    document.documentElement.lang.startsWith("en")
      ? "Connect to another Gelabber instance"
      : "Mit einer anderen Gelabber-Instanz verbinden";
  const keys = (row) => [...row.querySelectorAll("dt > kbd")].map((k) => k.textContent);
  const place = () => {
    const rows = [...document.querySelectorAll(".shortcut-list > div:not([data-switch-server])")];
    // "Diese Übersicht" (Strg+/, in German Strg+Umschalt+7) and mute
    // (Strg+Umschalt+M) name the modifiers in the page's language and
    // keyboard.
    const help = rows.find((row) => ["/", "7"].includes(keys(row).at(-1)));
    const mute = rows.find((row) => keys(row).length === 3 && keys(row)[2] === "M");
    if (!help || !mute) return;
    let row = help.parentElement.querySelector(":scope > [data-switch-server]");
    if (!row) {
      row = help.cloneNode(true);
      row.dataset.switchServer = "";
      help.before(row);
    }
    const want = [...keys(mute).slice(0, 2), "S"];
    if (keys(row).join() !== want.join()) {
      row.querySelector("dt").replaceChildren(
        ...want.map((key) => Object.assign(document.createElement("kbd"), { textContent: key })),
      );
    }
    const dd = row.querySelector("dd");
    if (dd.textContent !== label()) dd.textContent = label();
  };
  new MutationObserver(place).observe(document, {
    childList: true,
    subtree: true,
    attributes: true,
    attributeFilter: ["lang"],
  });
})();
