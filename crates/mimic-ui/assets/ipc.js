(function () {
  let seq = 1;
  const pending = new Map();

  window.__mimicReceive = function (response) {
    if (!response || !response.id) return;
    const entry = pending.get(response.id);
    if (!entry) return;
    pending.delete(response.id);
    if (response.ok) {
      entry.resolve(response.data);
    } else {
      entry.reject(new Error(response.error || "Неизвестная ошибка"));
    }
  };

  function invoke(type, payload) {
    if (typeof window.__MIMIC_IPC_OVERRIDE__ === "function") {
      return Promise.resolve(window.__MIMIC_IPC_OVERRIDE__(type, payload));
    }
    return new Promise((resolve, reject) => {
      if (!window.ipc || typeof window.ipc.postMessage !== "function") {
        reject(new Error("IPC-канал недоступен"));
        return;
      }
      const id = "req-" + seq++;
      pending.set(id, { resolve, reject });
      const msg = payload === undefined ? { id, type } : { id, type, payload };
      window.ipc.postMessage(JSON.stringify(msg));
    });
  }

  function showToast(text, kind) {
    const host = document.getElementById("toast-host");
    if (!host || !text) return;
    const node = document.createElement("div");
    node.className = "toast" + (kind ? " " + kind : "");
    node.textContent = text;
    host.appendChild(node);
    while (host.children.length > 4) {
      host.removeChild(host.firstChild);
    }
    setTimeout(() => {
      if (node.parentNode) node.parentNode.removeChild(node);
    }, kind === "error" ? 4500 : 2800);
  }

  function osLabel(os) {
    if (os === "MacOs") return "macOS";
    if (os === "Windows") return "Windows";
    if (os === "Linux") return "Linux";
    return os || "macOS";
  }

  function protoLabel(protocol) {
    if (protocol === "Socks5") return "SOCKS5";
    if (protocol === "Http") return "HTTP";
    if (protocol === "Https") return "HTTPS";
    return "Прямое";
  }

  function proxyEndpoint(cfg) {
    if (!cfg || cfg.protocol === "Direct" || !cfg.host) return "Прямое";
    return cfg.host + ":" + cfg.port;
  }

  function formatProxyUri(cfg) {
    if (!cfg || cfg.protocol === "Direct" || !cfg.host) return "";
    const scheme = cfg.protocol === "Socks5" ? "socks5" : cfg.protocol.toLowerCase();
    const auth = cfg.username
      ? encodeURIComponent(cfg.username) + ":" + encodeURIComponent(cfg.password || "") + "@"
      : "";
    return scheme + "://" + auth + cfg.host + ":" + cfg.port;
  }

  function parseProxyLocal(raw, defaultProtocol) {
    const trimmed = String(raw || "").trim();
    if (!trimmed) return null;
    let protocol = defaultProtocol || "Socks5";
    let rest = trimmed;

    const schemeMatch = rest.match(/^(socks5h?|socks|https?|http):\/\/(.*)$/i);
    if (schemeMatch) {
      const s = schemeMatch[1].toLowerCase();
      if (s.startsWith("socks")) protocol = "Socks5";
      else if (s === "https") protocol = "Https";
      else protocol = "Http";
      rest = schemeMatch[2].replace(/\/.*$/, "");
    }

    let username = null;
    let password = null;
    let host = "";
    let port = 0;

    if (rest.includes("@")) {
      const idx = rest.lastIndexOf("@");
      const creds = rest.slice(0, idx);
      const hp = rest.slice(idx + 1);
      const cIdx = creds.indexOf(":");
      if (cIdx >= 0) {
        username = decodePart(creds.slice(0, cIdx));
        password = decodePart(creds.slice(cIdx + 1));
      } else if (creds) {
        username = decodePart(creds);
        password = "";
      }
      const parsedHp = splitHostPort(hp);
      if (!parsedHp) return null;
      host = parsedHp.host;
      port = parsedHp.port;
    } else {
      const parts = rest.split(":");
      if (parts.length >= 4 && /^\d+$/.test(parts[1])) {
        host = parts[0].trim();
        port = Number(parts[1]);
        username = parts[2];
        password = parts.slice(3).join(":");
      } else {
        const parsedHp = splitHostPort(rest);
        if (!parsedHp) return null;
        host = parsedHp.host;
        port = parsedHp.port;
      }
    }

    if (!host || !Number.isInteger(port) || port < 1 || port > 65535) {
      return null;
    }
    return { protocol, host, port, username: username || null, password: password || null, tls_mitm: true };
  }

  function splitHostPort(text) {
    const value = text.trim();
    if (value.startsWith("[")) {
      const end = value.indexOf("]");
      if (end < 0 || value[end + 1] !== ":") return null;
      const host = value.slice(1, end);
      const port = Number(value.slice(end + 2));
      return Number.isInteger(port) ? { host, port } : null;
    }
    const idx = value.lastIndexOf(":");
    if (idx <= 0) return null;
    const host = value.slice(0, idx).trim();
    const port = Number(value.slice(idx + 1).trim());
    return Number.isInteger(port) ? { host, port } : null;
  }

  function decodePart(value) {
    try {
      return decodeURIComponent(value);
    } catch {
      return value;
    }
  }

  function formatBytes(bytes) {
    if (!bytes || bytes <= 0) return "0 МБ";
    return (bytes / (1024 * 1024)).toFixed(1) + " МБ";
  }

  function copyToClipboard(text, okLabel) {
    if (!text) return;
    const fallback = () => {
      const ta = document.createElement("textarea");
      ta.value = text;
      ta.style.cssText = "position:fixed;opacity:0;pointer-events:none";
      document.body.appendChild(ta);
      ta.select();
      const ok = document.execCommand("copy");
      document.body.removeChild(ta);
      showToast(ok ? okLabel : "Не удалось скопировать", ok ? "ok" : "error");
    };
    if (navigator.clipboard && navigator.clipboard.writeText) {
      navigator.clipboard.writeText(text).then(() => showToast(okLabel, "ok"), fallback);
    } else {
      fallback();
    }
  }

  window.MimicBridge = {
    invoke,
    showToast,
    copyToClipboard,
    osLabel,
    protoLabel,
    proxyEndpoint,
    formatProxyUri,
    parseProxyLocal,
    formatBytes,
  };
})();
