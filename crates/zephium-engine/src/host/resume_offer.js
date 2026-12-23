function (offset, fraction, label) {
  const root = document.documentElement;
  const host = document.createElement("div");
  const button = document.createElement("button");
  const dark = matchMedia("(prefers-color-scheme: dark)").matches;
  button.type = "button";
  button.textContent = label;
  // Set one property at a time: a page's style policy does not refuse these.
  Object.assign(button.style, {
    position: "fixed",
    left: "50%",
    bottom: "20px",
    transform: "translateX(-50%)",
    zIndex: "2147483647",
    margin: "0",
    padding: "9px 18px",
    maxWidth: "calc(100vw - 32px)",
    whiteSpace: "nowrap",
    overflow: "hidden",
    textOverflow: "ellipsis",
    font: '500 13px/18px "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif',
    letterSpacing: "normal",
    color: dark ? "#f2f2f3" : "#1d1d1f",
    background: dark ? "#2a2a2d" : "#ffffff",
    border: "1px solid " + (dark ? "rgba(255,255,255,.14)" : "rgba(0,0,0,.12)"),
    borderRadius: "999px",
    boxShadow: "0 8px 28px rgba(0,0,0,.24)",
    cursor: "pointer",
  });
  host.attachShadow({ mode: "closed" }).append(button);
  const gone = () => {
    host.remove();
    removeEventListener("scroll", gone, true);
  };
  button.addEventListener("click", (event) => {
    if (!event.isTrusted) return;
    gone();
    const end = root.scrollHeight - innerHeight;
    scrollTo({
      top: offset <= end ? offset : fraction * end,
      behavior: matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth",
    });
  });
  addEventListener("scroll", gone, true);
  setTimeout(gone, 8000);
  root.append(host);
}
