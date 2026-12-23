export * as preview from "./lib/preview.svelte";
export const loadAppearance = () => import("./components/appearance/AppearanceEditor.svelte");
export const loadPasswordSettings = () => import("./components/sections/PasswordsPage.svelte");
export const loadSettings = () => import("./components/Settings.svelte");
export { default as SettingsNavigation } from "./components/SettingsNavigation.svelte";
export { handleNativeSection } from "./lib/settings-state.svelte";
export const loadOldPasswordsQuestion = () => import("./components/OldPasswordsQuestion.svelte");
export const loadClearSiteData = () => import("./components/ClearSiteData.svelte");
