(() => {
  const buttons = document.querySelectorAll(".seg-btn");
  const windowsPanel = document.getElementById("panel-windows");
  const androidPanel = document.getElementById("panel-android");

  buttons.forEach((btn) => {
    btn.addEventListener("click", () => {
      const target = btn.getAttribute("data-platform");
      buttons.forEach((b) => {
        const active = b === btn;
        b.classList.toggle("is-active", active);
        b.setAttribute("aria-selected", active ? "true" : "false");
      });
      if (windowsPanel && androidPanel) {
        windowsPanel.classList.toggle("is-hidden", target !== "windows");
        androidPanel.classList.toggle("is-hidden", target !== "android");
      }
    });
  });

  const copyBtn = document.getElementById("copy-cmd-btn");
  const cmdEl = document.getElementById("verify-cmd");
  const statusEl = document.getElementById("copy-status");

  if (copyBtn && cmdEl && statusEl) {
    copyBtn.addEventListener("click", async () => {
      const text = cmdEl.textContent || "";
      try {
        await navigator.clipboard.writeText(text);
        copyBtn.textContent = "Copied";
        statusEl.textContent = "Verification command copied to clipboard.";
        setTimeout(() => {
          copyBtn.textContent = "Copy";
        }, 1800);
      } catch {
        statusEl.textContent = "Clipboard access unavailable. Select and copy the command manually.";
      }
    });
  }
})();
