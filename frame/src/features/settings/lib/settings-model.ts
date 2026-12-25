import * as m from "$shared/i18n/messages";
import { preferences } from "$domain/preferences";
import { fields } from "./catalog";
import { IS_WINDOWS } from "$shared/platform";
import {
  Settings01Icon,
  PaintBoardIcon,
  Add01Icon,
  Layers01Icon,
  Search01Icon,
  Shield01Icon,
  Key01Icon,
  KeyboardIcon,
  Globe02Icon,
  ChipIcon,
  Briefcase02Icon,
  Clock01Icon,
  DashboardSpeed01Icon,
  InformationCircleIcon,
  UserMultiple02Icon,
  UserCircleIcon,
  Mortarboard02Icon,
  Brain01Icon,
  Plug01Icon,
  DashboardSquare02Icon,
  PuzzleIcon,
} from "@hugeicons/core-free-icons";
/** Every settings page. Ids are deep-link targets, so a rename changes titles
 *  only; `categories` below says where each page stands. */
export const sections = [
  {
    id: "account",
    title: m.account_title,
    description: m.account_section_description,
    icon: UserCircleIcon,
  },
  {
    id: "general",
    title: m.section_general,
    description: m.section_general_description,
    icon: Settings01Icon,
  },
  {
    id: "appearance",
    title: m.section_appearance,
    description: m.section_appearance_description,
    icon: PaintBoardIcon,
  },
  {
    id: "tabs",
    title: m.folio_tabs,
    description: m.section_tabs_description,
    icon: Layers01Icon,
  },
  {
    id: "newtab",
    title: m.section_newtab,
    description: m.section_newtab_description,
    icon: Add01Icon,
  },
  {
    id: "search",
    title: m.section_search,
    description: m.section_search_description,
    icon: Search01Icon,
  },
  {
    id: "privacy",
    title: m.section_privacy,
    description: m.section_privacy_description,
    icon: Shield01Icon,
  },
  {
    id: "passwords",
    title: m.menu_passwords,
    description: m.settings_passwords_desc,
    icon: Key01Icon,
  },
  {
    id: "focus",
    title: m.section_focus,
    description: m.section_focus_description,
    icon: Clock01Icon,
  },
  {
    id: "performance",
    title: m.section_performance,
    description: m.section_performance_description,
    icon: DashboardSpeed01Icon,
  },
  {
    id: "profiles",
    title: m.section_profiles,
    description: m.section_profiles_description,
    icon: UserMultiple02Icon,
  },
  {
    id: "extensions",
    title: m.section_extensions,
    description: m.section_extensions_description,
    icon: PuzzleIcon,
  },
  {
    id: "work",
    title: m.section_work,
    description: m.ai_switch_section_description,
    icon: Briefcase02Icon,
  },
  {
    id: "ai",
    title: m.section_ai,
    description: m.section_ai_description,
    icon: ChipIcon,
  },
  {
    id: "skills",
    title: m.section_skills,
    description: m.section_skills_description,
    icon: Mortarboard02Icon,
  },
  {
    id: "memory",
    title: m.section_memory,
    description: m.section_memory_description,
    icon: Brain01Icon,
  },
  {
    id: "sites",
    title: m.section_sites,
    description: m.section_sites_description,
    icon: Globe02Icon,
  },
  {
    id: "mcp",
    title: m.section_mcp,
    description: m.section_mcp_description,
    icon: Plug01Icon,
  },
  {
    id: "features",
    title: m.section_features,
    description: m.section_features_description,
    icon: DashboardSquare02Icon,
  },
  {
    id: "shortcuts",
    title: m.section_shortcuts,
    description: m.section_shortcuts_description,
    icon: KeyboardIcon,
  },
  {
    id: "about",
    title: m.section_about,
    description: m.section_about_description,
    icon: InformationCircleIcon,
  },
] as const;
export type SettingsSection = (typeof sections)[number]["id"];
/** Placeholder settings, made to review a design before it works, appear
 *  only in development builds. A release offers only what works. */
export const showPreviews = import.meta.env.DEV;
/** Pages that leave with their feature's switch. */
const featureSections: Partial<Record<SettingsSection, () => boolean>> = {
  work: () => preferences.enabled("work"),
  focus: () => preferences.enabled("time"),
  ai: preferences.workEnabled,
  skills: preferences.workEnabled,
  memory: preferences.workEnabled,
  sites: preferences.workEnabled,
  mcp: preferences.workEnabled,
};
export const shownSections = () =>
  sections.filter((section) => featureSections[section.id]?.() ?? true);
type Category = {
  id: SettingsSection;
  title: () => string;
  /** Pages shown one after another under the category's own. */
  parts: readonly SettingsSection[];
  /** Pages opened from the category, with a way back. */
  pages: readonly SettingsSection[];
};
/** The sidebar, in order. Each category is named by its own first page. */
export const categories: readonly Category[] = [
  { id: "account", title: m.account_title, parts: [], pages: [] },
  { id: "general", title: m.section_general, parts: [], pages: ["profiles"] },
  { id: "appearance", title: m.section_appearance, parts: [], pages: ["newtab"] },
  { id: "tabs", title: m.category_tabs_search, parts: ["search"], pages: [] },
  { id: "privacy", title: m.category_privacy, parts: [], pages: [] },
  { id: "passwords", title: m.menu_passwords, parts: [], pages: [] },
  {
    id: "work",
    title: m.category_ai,
    parts: [],
    pages: ["ai", "skills", "memory", "sites", "mcp"],
  },
  { id: "features", title: m.category_tools, parts: [], pages: ["focus", "extensions"] },
  { id: "performance", title: m.category_system, parts: [], pages: ["shortcuts", "about"] },
];
export const categoryOf = (id: SettingsSection) =>
  categories.find(
    (category) => category.id === id || category.parts.includes(id) || category.pages.includes(id),
  )!;
export function searchSettings(query: string) {
  const words = query.trim().toLocaleLowerCase().split(/\s+/u);
  const matches = (text: string) => words.every((word) => text.toLocaleLowerCase().includes(word));
  const offered = shownSections();
  const shown = new Set<string>(offered.map((section) => section.id));
  const preferences = Object.entries(fields)
    .filter(
      ([, field]) =>
        shown.has(field.section) &&
        (showPreviews || !("preview" in field)) &&
        (!("windowsOnly" in field) || IS_WINDOWS) &&
        matches(field.label() + " " + field.description()),
    )
    .map(([id, field]) => ({
      id,
      section: field.section,
      label: field.label,
      description: field.description,
      target: id as string | null,
    }));
  const destinations = offered
    .filter(
      (section) =>
        matches(section.title()) && !preferences.some((field) => field.section === section.id),
    )
    .map((section) => ({
      id: `section:${section.id}`,
      section: section.id,
      label: section.title,
      description: section.description,
      target: null as string | null,
    }));
  return [...destinations, ...preferences];
}
export function searchSections(query: string) {
  const words = query.trim().toLocaleLowerCase().split(/\s+/u);
  return shownSections().filter((section) =>
    words.every((word) =>
      [
        section.title(),
        section.description(),
        ...Object.values(fields)
          .filter(
            (f) =>
              f.section === section.id &&
              (showPreviews || !("preview" in f)) &&
              (!("windowsOnly" in f) || IS_WINDOWS),
          )
          .flatMap((f) => [f.label(), f.description()]),
      ]
        .join(" ")
        .toLocaleLowerCase()
        .includes(word),
    ),
  );
}
