import type { IconSvgElement } from "@hugeicons/svelte";
import { Alert02Icon, RefreshIcon, Shield01Icon } from "@hugeicons/core-free-icons";
import * as m from "$shared/i18n/messages";
import type { SidebarCardAction } from "$shared/ui/SidebarCard";
import { runtime } from "$domain/runtime";
import * as notices from "./notices.svelte";
import type { UpdateCard, UpdatePill } from "./select";

export type CardView = {
  key: string;
  title: string;
  detail?: string;
  items?: string[];
  icon: IconSvgElement;
  actions: SidebarCardAction[];
  dismiss: () => void;
  /** A passing notice leaves on its own; one that asks for action stays. */
  expires?: number;
};

export function cardView(card: UpdateCard): CardView {
  if (card.kind === "session") {
    return {
      key: "session",
      title: m.session_set_aside_title(),
      detail: m.session_set_aside_detail(),
      icon: Alert02Icon,
      actions: [],
      dismiss: notices.dismissSession,
    };
  }
  if (card.kind === "cleanup") {
    return {
      key: "cleanup",
      title: m.runtime_cleanup_title(),
      detail: m.runtime_cleanup_detail(),
      icon: Shield01Icon,
      actions: [],
      dismiss: notices.dismissCleanup,
    };
  }
  if (card.target === "browser_runtime") {
    return {
      key: "security:browser_runtime",
      title: m.update_webview_title(),
      detail: m.update_webview_detail(),
      icon: Shield01Icon,
      actions: [],
      dismiss: notices.dismissSecurity,
    };
  }
  return {
    key: "security:operating_system",
    title: m.update_security_system_title(),
    detail: m.update_security_detail(),
    icon: Shield01Icon,
    actions: [],
    dismiss: notices.dismissSecurity,
  };
}

export const PILL_ICON = RefreshIcon;

export const pillLabel = (pill: UpdatePill) =>
  pill.reason === "profile" ? m.navigation_error_restart() : m.update_restart_finish();

export const pillBusy = (pill: UpdatePill) => pill.pending;

export function activatePill(pill: UpdatePill) {
  if (!pill.pending) void runtime.relaunch();
}
