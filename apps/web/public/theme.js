// Puts the theme on the page before anything is drawn, so it never flashes in the wrong one. The service
// allows no script inside the HTML, so this is a file of its own. src/lib/stores/theme.ts does the same
// later, and a test holds the two to one key.
(() => {
  let choice = null;
  try {
    choice = localStorage.getItem("anyrig.theme");
  } catch {
    // A browser that keeps nothing follows the system.
  }
  const dark = choice === "dark" || (choice !== "light" && matchMedia("(prefers-color-scheme: dark)").matches);
  document.documentElement.dataset.theme = dark ? "dark" : "light";
})();
