(() => {
  const buttons = document.querySelectorAll(".seg-btn");
  const panels = {
    windows: document.getElementById("panel-windows"),
    linux: document.getElementById("panel-linux"),
    android: document.getElementById("panel-android"),
    web: document.getElementById("panel-web"),
  };

  buttons.forEach((btn) => {
    btn.addEventListener("click", () => {
      const target = btn.getAttribute("data-platform");
      buttons.forEach((b) => {
        const active = b === btn;
        b.classList.toggle("is-active", active);
        b.setAttribute("aria-selected", active ? "true" : "false");
      });
      Object.entries(panels).forEach(([key, el]) => {
        if (el) el.classList.toggle("is-hidden", key !== target);
      });
    });
  });

  const copyBtn = document.getElementById("copy-cmd-btn");
  const cmdEl = document.getElementById("verify-cmd");
  const statusEl = document.getElementById("copy-status");

  if (copyBtn && cmdEl && statusEl) {
    copyBtn.addEventListener("click", async () => {
      try {
        await navigator.clipboard.writeText(cmdEl.textContent || "");
        copyBtn.textContent = "Copied";
        statusEl.textContent = "Verification command copied to clipboard.";
        setTimeout(() => {
          copyBtn.textContent = "Copy";
        }, 1800);
      } catch {
        statusEl.textContent = "Clipboard access unavailable. Select and copy manually.";
      }
    });
  }

  // Local in-browser SHA-256 verifier (Web Crypto API, zero uploads)
  const fileInput = document.getElementById("hash-file-input");
  const fileNameEl = document.getElementById("hash-file-name");
  const hashRow = document.getElementById("hash-output-row");
  const hashOut = document.getElementById("hash-output");
  const copyHashBtn = document.getElementById("copy-hash-btn");

  if (fileInput && fileNameEl && hashRow && hashOut) {
    fileInput.addEventListener("change", async () => {
      const file = fileInput.files && fileInput.files[0];
      if (!file) return;
      fileNameEl.textContent = `${file.name} (${(file.size / (1024 * 1024)).toFixed(2)} MB)`;
      hashOut.textContent = "Computing SHA-256 locally...";
      hashRow.classList.remove("is-hidden");
      try {
        const buf = await file.arrayBuffer();
        const digest = await crypto.subtle.digest("SHA-256", buf);
        const hex = Array.from(new Uint8Array(digest))
          .map((b) => b.toString(16).padStart(2, "0"))
          .join("");
        hashOut.textContent = hex;
        if (statusEl) {
          statusEl.textContent = "Computed locally in your browser. Nothing was uploaded.";
        }
      } catch {
        hashOut.textContent = "Could not compute SHA-256 in this browser.";
      }
    });
  }

  if (copyHashBtn && hashOut && statusEl) {
    copyHashBtn.addEventListener("click", async () => {
      try {
        await navigator.clipboard.writeText(hashOut.textContent || "");
        copyHashBtn.textContent = "Copied";
        statusEl.textContent = "SHA-256 digest copied to clipboard.";
        setTimeout(() => {
          copyHashBtn.textContent = "Copy Hash";
        }, 1800);
      } catch {
        statusEl.textContent = "Clipboard access unavailable. Select and copy manually.";
      }
    });
  }

  // Client-side #pair handler for universal camera / Google Lens QR scans.
  // URL fragments are never sent to the web server.
  function handlePairFragment() {
    const hash = window.location.hash || "";
    if (!hash.startsWith("#pair?")) return;
    const params = new URLSearchParams(hash.slice("#pair?".length));
    const uri = params.get("u") || "";
    if (!uri.startsWith("mirrora://pair")) return;
    const panel = document.getElementById("pair-panel");
    const uriText = document.getElementById("pair-uri-text");
    const openLink = document.getElementById("open-pair-app");
    const copyPairBtn = document.getElementById("copy-pair-btn");
    const pairStatus = document.getElementById("pair-status");
    if (!panel || !uriText || !openLink) return;
    panel.classList.remove("is-hidden");
    uriText.textContent = uri;
    openLink.setAttribute("href", uri);
    if (copyPairBtn && pairStatus) {
      copyPairBtn.addEventListener("click", async () => {
        try {
          await navigator.clipboard.writeText(uri);
          copyPairBtn.textContent = "Copied";
          pairStatus.textContent = "Pairing link copied.";
          setTimeout(() => {
            copyPairBtn.textContent = "Copy Link";
          }, 1800);
        } catch {
          pairStatus.textContent = "Clipboard access unavailable. Copy the link manually.";
        }
      });
    }
  }
  handlePairFragment();
  window.addEventListener("hashchange", handlePairFragment);
})();
