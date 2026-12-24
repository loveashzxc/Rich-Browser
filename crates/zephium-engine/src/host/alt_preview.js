// Alt and click on a link asks for a quick look at it instead of the runtime's
// own download. The odd window size is how the browser tells it from a tab; a
// page asking for the same gets no more than a look it could have opened as a
// tab anyway.
(() => {
  const open = window.open;
  // Taken on the way down: a page that stops the click from bubbling would
  // otherwise leave the runtime to download the link.
  const take = (event) => {
    if (!event.isTrusted || event.defaultPrevented || event.button !== 0) return;
    if (!event.altKey || event.ctrlKey || event.shiftKey || event.metaKey) return;
    const link = event
      .composedPath()
      .find((node) => node instanceof HTMLAnchorElement || node instanceof HTMLAreaElement);
    if (!link || (link.protocol !== "https:" && link.protocol !== "http:")) return;
    event.preventDefault();
    open.call(window, link.href, "_blank", "noopener,width=119,height=117");
  };
  addEventListener("click", take, true);
})();
