// Picks the theme from the address before the first paint: page.html?theme=light
document.documentElement.dataset.theme = new URLSearchParams(location.search).get("theme") || "dark";
