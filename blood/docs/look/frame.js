// Fills the parts every mockup shares (rail, sidebar, user panel, call bar). The mockups are
// pictures of a state; nothing here reacts.

const i = (name, size = "") => `<i class="i ${size} i-${name}"></i>`;
const av = (letter, tile, size = "", presence = "", more = "") =>
  `<span class="av ${size} t${tile} ${more}">${letter}${presence ? `<span class="p ${presence}"></span>` : ""}</span>`;
const people = { lena: ["L", 1], mira: ["M", 7], tom: ["T", 3], jonas: ["J", 6], ada: ["A", 8] };
const person = (id, size = "", presence = "", more = "") => av(people[id][0], people[id][1], size, presence, more);

const rail = (current) => `
  <nav class="rail on-rail" aria-label="Server">
    <span class="srv home ${current === "home" ? "current" : ""}">${i("message", "lg")}<span class="badge">1</span></span>
    <span class="sep"></span>
    <span class="srv tile-sq t4 ${current === "wo" ? "current" : ""}">Wo<span class="mark">${i("speaker", "sm")}</span></span>
    <span class="srv tile-sq t5 unread">Sp</span>
    <span class="srv tile-sq t2">Ku<span class="badge">3</span></span>
    <span class="srv add">${i("plus")}</span>
    <span class="srv home">${i("compass", "lg")}</span>
  </nav>`;

const channel = (kind, name, current, extra = "", cls = "") =>
  `<li class="row ${cls} ${current === name ? "current" : ""}">${cls.includes("unread") ? '<span class="dot"></span>' : ""}${i(kind, "sm")}<span class="cut grow">${name}</span>${extra}</li>`;
const seat = (id, name, icons = "") => `<li class="row sub">${person(id, "s24")}<span class="cut grow">${name}</span>${icons}</li>`;

const serverSidebar = (current, inCall = false) => `
  <aside class="sidebar on-panel">
    <div class="top"><b class="head cut grow">Wohnzimmer</b><span class="btn bare icon sm">${i("down", "sm")}</span></div>
    <div class="scroll">
      <ul class="list">${channel("home", "Übersicht", current)}</ul>
      <div class="group">${i("down", "sm")}<span class="caps">Allgemein</span></div>
      <ul class="list">
        ${channel("hash", "allgemein", current)}
        ${channel("hash", "spiele", current, "", "unread")}
        ${channel("hash", "musik", current, '<span class="badge">2</span>', "unread")}
        ${channel("forum", "ideen", current)}
      </ul>
      <div class="group">${i("down", "sm")}<span class="caps">Sprache</span></div>
      <ul class="list">
        ${channel("speaker", "Sofa", current, '<span class="badge live">LIVE</span>')}
        ${seat("jonas", "Jonas", `<i class="i sm i-live" style="color:var(--lr-live-text)"></i>`)}
        ${seat("mira", "Mira", `<i class="i sm i-mic-off" style="color:var(--lr-danger-text)"></i>`)}
        ${seat("tom", "Tom")}
        ${inCall ? seat("lena", "Lena") : ""}
        ${channel("speaker", "Kino", current)}
        ${channel("lock", "Planung", current)}
      </ul>
    </div>
  </aside>`;

const settingsSidebar = (title, groups, current) => `
  <aside class="sidebar on-panel">
    <div class="top" style="padding-left:var(--s3)"><span class="btn bare icon sm">${i("back", "sm")}</span><b class="head cut grow">${title}</b></div>
    <div class="scroll">${groups.map(([name, rows]) => `
      <div class="group"><span class="caps">${name}</span></div>
      <ul class="list">${rows.map(([icon, label]) => `<li class="row ${label === current ? "current" : ""}">${i(icon, "sm")}<span class="cut grow">${label}</span></li>`).join("")}</ul>`).join("")}
    </div>
  </aside>`;

const userPanel = (status = "Online") => `
  <div class="userpanel on-panel">${person("lena", "", "online")}<span class="two"><b class="cut">Lena</b><span class="cut">${status}</span></span><span class="btn bare icon">${i("settings")}</span></div>`;

const callBar = () => `
  <div class="callbar on-panel">
    <div class="where">${i("signal")}<span class="two"><b class="cut">Sofa · Wohnzimmer</b><span class="num">Verbunden · 42:07</span></span></div>
    <div class="controls">
      <span class="split"><span class="btn quiet">${i("mic")}Mikrofon</span><span class="btn quiet">${i("down", "sm")}</span></span>
      <span class="split"><span class="btn quiet">${i("headphones")}Ton</span><span class="btn quiet">${i("down", "sm")}</span></span>
      <span class="btn off">${i("video-off")}Kamera</span>
      <span class="btn quiet">${i("live")}Live gehen</span>
      <span class="btn bare icon">${i("more")}</span>
    </div>
    <div class="end"><span class="btn danger">${i("leave")}Verlassen</span></div>
  </div>`;

for (const el of document.querySelectorAll("[data-fill]")) {
  const [what, arg, arg2] = el.dataset.fill.split(":");
  const html = { rail: () => rail(arg), server: () => serverSidebar(arg, arg2 === "call"), user: () => userPanel(arg), callbar: callBar,
    settings: () => settingsSidebar(arg, window.sections, arg2) }[what]();
  el.outerHTML = html;
}
for (const el of document.querySelectorAll("[data-av]")) {
  const [id, size, presence, more] = el.dataset.av.split(":");
  el.outerHTML = person(id, size || "", presence || "", more || "");
}
