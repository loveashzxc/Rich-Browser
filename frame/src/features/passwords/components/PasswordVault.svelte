<script lang="ts">
  import type { ComponentProps } from "svelte";
  import PasswordVaultSettingsPreview from "./PasswordVaultSettingsPreview.svelte";

  type View = ComponentProps<typeof PasswordVaultSettingsPreview>;
  let {
    scope,
    entries,
    status,
    labels,
    reveal,
    onimport,
    onhealth,
    actions,
  }: Pick<View, "entries" | "status" | "labels" | "onimport" | "onhealth"> & {
    /** Opaque native generation, renewed even on a return to the same profile. */
    scope: string | null;
    actions?: NonNullable<View["editor"]>["actions"];
    reveal: (scope: string, id: string) => Promise<string | null>;
  } = $props();

  let generation = 0;
  let verification = $state<View["verification"]>("locked");
  let revealed = $state.raw<View["revealed"]>(null);

  function hide() {
    generation++;
    revealed = null;
    verification = "locked";
  }

  $effect.pre(() => {
    void scope;
    void status;
    void entries;
    hide();
    return hide;
  });

  async function request(id: string) {
    if (!scope || status !== "available" || verification === "verifying") return;
    const token = ++generation;
    const owner = scope;
    verification = "verifying";
    const value = await Promise.resolve()
      .then(() => reveal(owner, id))
      .catch(() => null);
    if (token !== generation || owner !== scope || status !== "available") return;
    if (document.hidden || !document.hasFocus()) {
      hide();
      return;
    }
    verification = value ? "locked" : "cancelled";
    revealed = value ? { id, value } : null;
  }

  function dismiss() {
    if (document.hidden) hide();
  }
</script>

<svelte:window
  onkeydown={(event) => {
    if (event.key === "Escape") hide();
  }}
/>
<svelte:document onvisibilitychange={dismiss} />
{#key scope}
  <PasswordVaultSettingsPreview
    {labels}
    {entries}
    editor={scope && actions ? { scope, actions } : undefined}
    status={scope ? status : "unavailable"}
    {verification}
    {revealed}
    onreveal={request}
    onhide={hide}
    onimport={() => {
      hide();
      onimport();
    }}
    onhealth={() => {
      hide();
      onhealth();
    }}
  />
{/key}
