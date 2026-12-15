(function () {
  function svg(body, size) {
    const s = size || 16;
    return '<svg width="' + s + '" height="' + s + '" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">' + body + '</svg>';
  }

  function brandMark(size) {
    const s = size || 18;
    return '<svg width="' + s + '" height="' + s + '" viewBox="0 0 24 24" fill="none" aria-hidden="true">'
      + '<path d="M10.2 8.5H14Q15.4 8.5 15 9.9L13.7 14.9C13 17.6 10.8 19.5 8 19.5H4.4Q3 19.5 3.4 18.1L4.7 13.1C5.4 10.4 7.6 8.5 10.2 8.5Z" fill="#3B82F6"/>'
      + '<path d="M15.8 4.5H19.6Q21 4.5 20.6 5.9L19.3 10.9C18.6 13.6 16.4 15.5 13.6 15.5H10Q8.6 15.5 9 14.1L10.3 9.1C11 6.4 13.2 4.5 15.8 4.5Z" fill="#F8FAFC" fill-opacity="0.92" stroke="#FFFFFF" stroke-opacity="0.45" stroke-width="0.6"/>'
      + '</svg>';
  }

  const ICONS = {
    logo: (s) => brandMark(s || 18),
    profiles: (s) => svg('<rect x="3" y="4" width="18" height="16" rx="2.5"/><path d="M3 9h18"/><path d="M8 14h8"/>', s),
    running: (s) => svg('<circle cx="12" cy="12" r="9"/><polygon points="10 8.5 16 12 10 15.5 10 8.5" fill="currentColor" stroke="none"/>', s),
    proxy: (s) => svg('<path d="M12 3l7 3v5c0 4.5-3 8.2-7 10-4-1.8-7-5.5-7-10V6l7-3z"/><path d="M9.5 12l1.8 1.8 3.5-3.6"/>', s),
    folder: (s) => svg('<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7z"/>', s),
    tag: (s) => svg('<path d="M4 11V5a1 1 0 0 1 1-1h6l8.5 8.5a1.5 1.5 0 0 1 0 2.1l-4.9 4.9a1.5 1.5 0 0 1-2.1 0L4 11z"/><circle cx="8.5" cy="8.5" r="1.2" fill="currentColor" stroke="none"/>', s),
    search: (s) => svg('<circle cx="11" cy="11" r="7"/><path d="M20 20l-3.8-3.8"/>', s),
    plus: (s) => svg('<path d="M12 5v14"/><path d="M5 12h14"/>', s),
    zap: (s) => svg('<path d="M13 2L4 14h7l-1 8 9-12h-7l1-8z"/>', s),
    play: (s) => svg('<polygon points="7 5 19 12 7 19 7 5" fill="currentColor" stroke="none"/>', s || 13),
    stop: (s) => svg('<rect x="6" y="6" width="12" height="12" rx="2" fill="currentColor" stroke="none"/>', s || 13),
    edit: (s) => svg('<path d="M4 20h4l10.5-10.5a2.1 2.1 0 0 0-3-3L5 17v3z"/><path d="M13.5 6.5l4 4"/>', s || 15),
    copy: (s) => svg('<rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/>', s || 15),
    trash: (s) => svg('<path d="M4 7h16"/><path d="M9 7V4h6v3"/><path d="M6 7l1 13a1.5 1.5 0 0 0 1.5 1.4h7A1.5 1.5 0 0 0 17 20l1-13"/>', s || 15),
    refresh: (s) => svg('<path d="M20 11a8 8 0 1 0 2 5.3"/><path d="M20 4v7h-7"/>', s || 15),
    check: (s) => svg('<path d="M5 12.5l4.5 4.5L19 7.5"/>', s || 15),
    sliders: (s) => svg('<path d="M4 6h16"/><path d="M4 12h16"/><path d="M4 18h16"/><circle cx="9" cy="6" r="2" fill="var(--bg-elevated)"/><circle cx="15" cy="12" r="2" fill="var(--bg-elevated)"/><circle cx="10" cy="18" r="2" fill="var(--bg-elevated)"/>', s || 15),
    sun: (s) => svg('<circle cx="12" cy="12" r="4"/><path d="M12 2v2.5M12 19.5V22M4.9 4.9l1.8 1.8M17.3 17.3l1.8 1.8M2 12h2.5M19.5 12H22M4.9 19.1l1.8-1.8M17.3 6.7l1.8-1.8"/>', s || 15),
    moon: (s) => svg('<path d="M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5z"/>', s || 15),
    chevron: (s) => svg('<path d="M6 9l6 6 6-6"/>', s || 15),
    close: (s) => svg('<path d="M6 6l12 12"/><path d="M18 6L6 18"/>', s || 16),
    upload: (s) => svg('<path d="M12 16V4"/><path d="M7 9l5-5 5 5"/><path d="M4 20h16"/>', s || 15),
    download: (s) => svg('<path d="M12 4v12"/><path d="M7 11l5 5 5-5"/><path d="M4 20h16"/>', s || 15),
    globe: (s) => svg('<circle cx="12" cy="12" r="9"/><path d="M3 12h18"/><path d="M12 3a13 13 0 0 1 0 18"/><path d="M12 3a13 13 0 0 0 0 18"/>', s || 15),
    lock: (s) => svg('<rect x="5" y="11" width="14" height="9" rx="2"/><path d="M8 11V8a4 4 0 0 1 8 0v3"/>', s || 13),
    unlock: (s) => svg('<rect x="5" y="11" width="14" height="9" rx="2"/><path d="M8 11V8a4 4 0 0 1 7.6-1.7"/>', s || 13),
    key: (s) => svg('<circle cx="8.5" cy="15.5" r="4.5"/><path d="M12 12l8-8"/><path d="M16 8l2 2"/><path d="M18.5 5.5l2 2"/>', s || 15),
    eye: (s) => svg('<path d="M2 12s3.8-6.5 10-6.5S22 12 22 12s-3.8 6.5-10 6.5S2 12 2 12z"/><circle cx="12" cy="12" r="3"/>', s || 14),
    eyeOff: (s) => svg('<path d="M3 3l18 18"/><path d="M10.6 10.6a2.5 2.5 0 0 0 3.5 3.5"/><path d="M9.9 5.2A10.7 10.7 0 0 1 12 5.5c6.2 0 10 6.5 10 6.5a17 17 0 0 1-3.3 4.1"/><path d="M6.3 6.8A16.8 16.8 0 0 0 2 12s3.8 6.5 10 6.5a10.4 10.4 0 0 0 3.2-.5"/>', s || 14),

    Chrome: (s) => svg('<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="3.4"/><path d="M12 8.6h8.2"/><path d="M9.1 13.7L5 6.6"/><path d="M14.9 13.7L10.8 20.8"/>', s || 15),
    Safari: (s) => svg('<circle cx="12" cy="12" r="9"/><polygon points="15.8 8.2 13.6 13.6 8.2 15.8 10.4 10.4 15.8 8.2"/>', s || 15),
    Edge: (s) => svg('<path d="M20 13.5A8 8 0 1 0 12 20h5.5"/><path d="M9 12.5a4.5 4.5 0 0 1 8.6-1.5c.4 1.3-.3 2.5-1.6 2.5H9.5"/>', s || 15),
    Firefox: (s) => svg('<circle cx="12" cy="12" r="9"/><path d="M16.5 7.5a6 6 0 1 0 1.2 6.8"/><path d="M12 8a4 4 0 0 1 3 6.5"/>', s || 15),

    MacOs: (s) => svg('<path d="M15.2 6.2c.6-.8 1-1.8.9-2.8-1 .1-2.1.6-2.7 1.4-.6.7-1.1 1.8-.9 2.8 1.1.1 2.1-.5 2.7-1.4z"/><path d="M18.3 13c0-2.1 1.7-3.1 1.8-3.2-1-1.5-2.6-1.7-3.1-1.7-1.3-.1-2.6.8-3.3.8-.7 0-1.7-.8-2.8-.8-1.4 0-2.8.8-3.5 2.1-1.5 2.6-.4 6.5 1.1 8.6.7 1 1.6 2.2 2.7 2.1 1.1 0 1.5-.7 2.8-.7 1.3 0 1.6.7 2.8.7 1.2 0 1.9-1 2.6-2.1.8-1.2 1.1-2.3 1.2-2.4-.1 0-2.3-.9-2.3-3.4z"/>', s || 15),
    Windows: (s) => svg('<path d="M4 5.5l7-1v7H4v-6z"/><path d="M13 4.2l7-1v8.3h-7V4.2z"/><path d="M4 13.5h7v6.8l-7-1v-5.8z"/><path d="M13 13.5h7v7.8l-7-1v-6.8z"/>', s || 15),
    Linux: (s) => svg('<path d="M9 9.5a3 3 0 0 1 6 0c0 2 2.5 3.6 2.5 6.8 0 2-1.5 3.2-3 3.2h-5c-1.5 0-3-1.2-3-3.2 0-3.2 2.5-4.8 2.5-6.8z"/><circle cx="10.6" cy="8.8" r="0.6" fill="currentColor" stroke="none"/><circle cx="13.4" cy="8.8" r="0.6" fill="currentColor" stroke="none"/><path d="M10.5 11.2h3"/>', s || 15),
  };

  function iconHtml(name, size) {
    const fn = ICONS[name] || ICONS.globe;
    return '<span class="ico">' + fn(size) + '</span>';
  }

  window.MimicIcons = { iconHtml };
})();
