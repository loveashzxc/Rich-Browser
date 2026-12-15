/**
 * Lends the keyboard to a menu without the element that had it noticing: a
 * field keeps its draft, its selection and the panel open around it. Its own
 * focus events are held back from the moment a menu opens until the keyboard
 * returns. If it goes elsewhere instead, the element is told it has left.
 */
export type Borrowed = {
  /** The element the keyboard returns to, if there was one. */
  readonly from: HTMLElement | null;
  /** Ends the loan. Returns whether the keyboard is back where it was. */
  end(back: boolean): boolean;
};

const HELD = ["blur", "focusout", "focus", "focusin", "change"] as const;

type TextField = HTMLInputElement | HTMLTextAreaElement;
const isTextField = (element: Element | null): element is TextField =>
  element instanceof HTMLInputElement || element instanceof HTMLTextAreaElement;

function keepSelection(from: HTMLElement | null): () => void {
  if (isTextField(from)) {
    const { selectionStart, selectionEnd, selectionDirection } = from;
    // Numbers and addresses keep theirs to themselves, and keep it on return.
    if (selectionStart === null) return () => {};
    return () =>
      from.setSelectionRange(selectionStart, selectionEnd, selectionDirection ?? undefined);
  }
  const selection = window.getSelection();
  if (!selection?.anchorNode || !selection.focusNode) return () => {};
  const { anchorNode, anchorOffset, focusNode, focusOffset } = selection;
  return () => {
    if (anchorNode.isConnected && focusNode.isConnected)
      selection.setBaseAndExtent(anchorNode, anchorOffset, focusNode, focusOffset);
  };
}

/** A change the field could not announce is announced when it would next be:
 *  as the keyboard leaves for good, or on Enter. */
function oweChange(field: HTMLElement) {
  const settle = (event: Event) => {
    if (event instanceof KeyboardEvent && event.key !== "Enter") return;
    field.removeEventListener("change", settle);
    field.removeEventListener("blur", settle);
    field.removeEventListener("keydown", settle, true);
    if (event.type !== "change") field.dispatchEvent(new Event("change", { bubbles: true }));
  };
  field.addEventListener("change", settle);
  field.addEventListener("blur", settle);
  field.addEventListener("keydown", settle, true);
}

/** `within` tells whether an element belongs to the menu taking the keyboard. */
export function borrowFocus(within: (element: Element) => boolean): Borrowed {
  const active = document.activeElement;
  const from = active instanceof HTMLElement && active !== document.body ? active : null;
  const restore = keepSelection(from);
  let changed = false;
  let left = false;
  let over = false;

  const hold = (event: Event) => {
    if (event.target !== from) return;
    event.stopImmediatePropagation();
    if (event.type === "change") changed = true;
    if (event.type === "blur") left = true;
  };
  if (from) for (const type of HELD) window.addEventListener(type, hold, true);
  const release = () => {
    for (const type of HELD) window.removeEventListener(type, hold, true);
  };

  return {
    from,
    end(back) {
      if (over) return false;
      over = true;
      const now = document.activeElement;
      const idle = now === null || now === document.body || now === from || within(now);
      if (back && idle) {
        if (from?.isConnected && now !== from) from.focus({ preventScroll: true });
        const returned = from === null || document.activeElement === from;
        if (returned) {
          restore();
          release();
          if (from && changed) oweChange(from);
          return true;
        }
      }
      release();
      if (from?.isConnected && left && document.activeElement !== from) {
        const relatedTarget = idle ? null : now;
        if (changed) from.dispatchEvent(new Event("change", { bubbles: true }));
        from.dispatchEvent(new FocusEvent("blur", { relatedTarget }));
        from.dispatchEvent(new FocusEvent("focusout", { bubbles: true, relatedTarget }));
      }
      return false;
    },
  };
}
