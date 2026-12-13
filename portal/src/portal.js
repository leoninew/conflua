(() => {
  const THEME_KEY = "conflua:portal:theme";

  // Installed Gate PWAs that still have start_url "/" jump directly to the console unless ?portal=1 is requested.
  function redirectStandalonePwaIfNeeded() {
    try {
      const params = new URLSearchParams(window.location.search);
      if (params.get("portal") === "1" || params.has("device")) {
        return;
      }
      const isStandalone =
        (typeof window.matchMedia === "function" &&
          window.matchMedia("(display-mode: standalone)").matches) ||
        window.navigator.standalone === true;
      if (isStandalone && (window.location.pathname === "/" || window.location.pathname === "/en/")) {
        window.location.replace("/connections");
      }
    } catch {
      // Ignore browser storage/media errors.
    }
  }

  function applyTheme(theme) {
    const dark = theme === "dark";
    const root = document.documentElement;
    root.classList.toggle("dark", dark);
    root.dataset.theme = dark ? "dark" : "light";
    root.style.colorScheme = dark ? "dark" : "light";
    const meta = document.querySelector('meta[name="theme-color"]');
    if (meta) {
      meta.setAttribute("content", dark ? "#0f1217" : "#f5f7fb");
    }
    const toggle = document.getElementById("theme-toggle");
    if (toggle) {
      toggle.setAttribute("aria-pressed", dark ? "true" : "false");
    }
  }

  function initThemeToggle() {
    const toggle = document.getElementById("theme-toggle");
    if (!toggle) {
      return;
    }
    toggle.setAttribute("aria-pressed", document.documentElement.classList.contains("dark") ? "true" : "false");
    toggle.addEventListener("click", () => {
      const next = document.documentElement.classList.contains("dark") ? "light" : "dark";
      applyTheme(next);
      try {
        window.localStorage.setItem(THEME_KEY, next);
      } catch {
        // Ignore storage errors in private mode.
      }
    });
  }

  function initTabGroup(groupEl) {
    const tabs = Array.from(groupEl.querySelectorAll('[role="tab"]'));
    if (!tabs.length) {
      return;
    }

    function activate(tab, moveFocus) {
      for (const candidate of tabs) {
        const selected = candidate === tab;
        candidate.setAttribute("aria-selected", selected ? "true" : "false");
        candidate.tabIndex = selected ? 0 : -1;
        const panelId = candidate.getAttribute("aria-controls");
        if (panelId) {
          const panel = document.getElementById(panelId);
          if (panel) {
            panel.hidden = !selected;
          }
        }
      }
      if (moveFocus) {
        tab.focus();
      }
    }

    for (const tab of tabs) {
      tab.addEventListener("click", () => activate(tab, false));
      tab.addEventListener("keydown", (event) => {
        const index = tabs.indexOf(tab);
        if (event.key === "ArrowRight") {
          event.preventDefault();
          activate(tabs[(index + 1) % tabs.length], true);
        } else if (event.key === "ArrowLeft") {
          event.preventDefault();
          activate(tabs[(index - 1 + tabs.length) % tabs.length], true);
        } else if (event.key === "Home") {
          event.preventDefault();
          activate(tabs[0], true);
        } else if (event.key === "End") {
          event.preventDefault();
          activate(tabs[tabs.length - 1], true);
        }
      });
    }
  }

  function initLightbox() {
    const lightbox = document.getElementById("portal-lightbox");
    const imgEl = document.getElementById("lightbox-img");
    const captionEl = document.getElementById("lightbox-caption");
    const closeBtn = document.getElementById("lightbox-close");
    if (!lightbox || !imgEl || !captionEl || !closeBtn) {
      return;
    }

    let lastTrigger = null;

    function close() {
      lightbox.hidden = true;
      document.body.style.overflow = "";
      if (lastTrigger && typeof lastTrigger.focus === "function") {
        lastTrigger.focus();
      }
      lastTrigger = null;
    }

    function open(trigger) {
      const img = trigger.querySelector("img");
      if (!img) {
        return;
      }
      lastTrigger = trigger;
      imgEl.src = img.currentSrc || img.src;
      imgEl.alt = img.alt;
      captionEl.textContent = trigger.dataset.caption || img.alt || "";
      lightbox.hidden = false;
      document.body.style.overflow = "hidden";
      closeBtn.focus();
    }

    for (const trigger of document.querySelectorAll(".zoom-trigger")) {
      trigger.addEventListener("click", () => open(trigger));
    }

    closeBtn.addEventListener("click", close);
    lightbox.addEventListener("click", (event) => {
      if (event.target === lightbox) {
        close();
      }
    });
    document.addEventListener("keydown", (event) => {
      if (event.key === "Escape" && !lightbox.hidden) {
        close();
      }
    });
  }

  redirectStandalonePwaIfNeeded();
  initThemeToggle();
  for (const group of document.querySelectorAll("[data-tab-group]")) {
    initTabGroup(group);
  }
  initLightbox();
})();
