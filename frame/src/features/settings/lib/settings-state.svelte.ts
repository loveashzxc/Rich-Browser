import type { SettingsSection } from "./settings-model";
let revision = $state(0);
export const selectionRevision = () => revision;
let current = $state<SettingsSection>("appearance");
let search = $state("");
let target = $state<string | null>(null);
export const section = () => current;
export const query = () => search;
export const highlighted = () => target;
export function setQuery(value: string) {
  search = value;
  target = null;
}
/** Pages that stand inside another one are reached by their first row. */
const WITHIN = {
  language: { section: "general", field: "languages.interface" },
  search: { section: "search", field: "search.provider" },
} as const;

export function select(value: SettingsSection | "language", field: string | null = null) {
  const within = value === "language" || value === "search" ? WITHIN[value] : null;
  revision++;
  current = within?.section ?? (value as SettingsSection);
  search = "";
  target = field ?? within?.field ?? null;
}

/** Every page another surface may open Settings at, by its id. */
const PAGES = [
  "language",
  "account",
  "general",
  "appearance",
  "tabs",
  "newtab",
  "search",
  "privacy",
  "passwords",
  "focus",
  "performance",
  "profiles",
  "extensions",
  "work",
  "ai",
  "skills",
  "memory",
  "sites",
  "mcp",
  "features",
  "shortcuts",
  "about",
] as const satisfies readonly (SettingsSection | "language")[];

export function handleNativeSection(id: string) {
  const section = id.slice("settings.section.".length);
  if (
    id.startsWith("settings.section.") &&
    (section === "connections" || section.startsWith("connections."))
  ) {
    const service = section.slice("connections.".length);
    select("mcp", service ? `connection.${decodeURIComponent(service).toLowerCase()}` : null);
    return;
  }
  if (id.startsWith("settings.section.") && (PAGES as readonly string[]).includes(section))
    select(section as SettingsSection | "language");
}
