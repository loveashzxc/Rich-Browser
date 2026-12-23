export { default as NativeVault } from "./components/NativeVault.svelte";
export {
  default as PasswordWorkspace,
  type VaultSession,
} from "./components/PasswordWorkspace.svelte";
export const loadPagePasswords = () => import("./components/PagePasswords.svelte");
export const loadFieldPasswords = () => import("./components/FieldPasswords.svelte");
