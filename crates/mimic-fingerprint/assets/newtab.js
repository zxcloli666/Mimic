(function () {
  "use strict";

  const form = document.getElementById("nav-form");
  const input = document.getElementById("nav-input");
  if (!form || !input) return;

  function resolveDestination(raw) {
    const trimmed = raw.trim();
    if (!trimmed) return null;

    if (/^(https?|about|chrome|file|view-source):/i.test(trimmed)) {
      return trimmed;
    }

    if (!/\s/.test(trimmed)) {
      if (
        /^localhost(:\d+)?(\/.*)?$/i.test(trimmed) ||
        /^(\d{1,3}\.){3}\d{1,3}(:\d+)?(\/.*)?$/.test(trimmed) ||
        /^\[[0-9a-fA-F:]+\](:\d+)?(\/.*)?$/.test(trimmed)
      ) {
        return "http://" + trimmed;
      }

      if (/^[a-zA-Z0-9-]+(\.[a-zA-Z0-9-]+)+(:\d+)?(\/.*)?$/.test(trimmed)) {
        return "https://" + trimmed;
      }
    }

    return "https://duckduckgo.com/?q=" + encodeURIComponent(trimmed);
  }

  form.addEventListener("submit", function (event) {
    event.preventDefault();
    const target = resolveDestination(input.value);
    if (target) {
      window.location.href = target;
    }
  });

  document.addEventListener("keydown", function (event) {
    if (event.key === "/" && document.activeElement !== input && !event.metaKey && !event.ctrlKey) {
      event.preventDefault();
      input.focus();
    } else if (event.key === "Escape" && document.activeElement === input) {
      input.value = "";
    }
  });
})();
