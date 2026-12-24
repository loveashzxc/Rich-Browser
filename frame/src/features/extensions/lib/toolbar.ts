import type { ExtensionActionView, WebExtensionView } from "$shared/ipc/bindings";
import { extensions } from "$domain/extensions";
import { webext } from "$domain/webext";
import * as m from "$shared/i18n/messages";

/** One extension as the toolbar shows it: with the current tab's action when
 *  there is one, and without it (a new tab has none) otherwise. */
export type ToolbarItem = {
  install: string;
  name: string;
  installed: WebExtensionView | null;
  action: ExtensionActionView | null;
};

function item(installed: WebExtensionView | null, action: ExtensionActionView | null): ToolbarItem {
  return {
    install: action?.runtime.install_id ?? installed!.install_id,
    name: action?.label || installed?.name || m.webext_action(),
    installed,
    action,
  };
}

export function toolbarItems(profile: string | null, tab: string | null): ToolbarItem[] {
  const actions = extensions.activeActions(profile, tab);
  const listed = webext
    .list()
    .filter((extension) => extension.enabled)
    .map((extension) =>
      item(
        extension,
        actions.find((action) => action.runtime.install_id === extension.install_id) ?? null,
      ),
    );
  // The action snapshot can reach the frame before the install catalog.
  const early = actions
    .filter((action) => !webext.byInstall(action.runtime.install_id))
    .map((action) => item(null, action));
  return [...listed, ...early];
}

/** A popup hangs from its extension's pinned button, else from the Extensions
 *  button, which stays, else from the end of the address row. */
export function popupAnchor(install: string, fallback: Element): DOMRect {
  return (
    document.querySelector(`[data-pinned-extension="${install}"]`) ??
    document.querySelector("[data-extensions-button]") ??
    document.querySelector("[data-extension-anchor]") ??
    fallback
  ).getBoundingClientRect();
}
