// Runs before the first paint (loaded blocking from app.html).
// Mirrors the logic in src/lib/theme.ts, src/lib/i18n and src/lib/platform.ts,
// but must stay dependency-free and synchronous. The settings are mirrored
// into localStorage by settings.svelte.ts.
(function () {
  var root = document.documentElement;
  var scheme = null;
  var language = null;
  var systemTag = null;
  try {
    scheme = localStorage.getItem("colourScheme");
    language = localStorage.getItem("uiLanguage");
    systemTag = localStorage.getItem("systemLocale");
  } catch (e) {}

  var dark =
    scheme === "dark" || (scheme !== "light" && window.matchMedia("(prefers-color-scheme: dark)").matches);
  root.dataset.theme = dark ? "dark" : "light";
  root.style.colorScheme = dark ? "dark" : "light";

  var ua = navigator.userAgent;
  root.dataset.platform = /Mac/.test(ua) ? "macos" : /Windows/.test(ua) ? "windows" : /Linux/.test(ua) ? "linux" : "other";

  var resolved = language === "de" || language === "en" ? language : systemTag || navigator.language;
  root.lang = /^de/i.test(resolved) ? "de" : "en";
})();
