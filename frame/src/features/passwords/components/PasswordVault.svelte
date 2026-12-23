<script lang="ts">
  import type { ComponentProps } from "svelte";
  import type { Answer } from "../lib/refusal";
  import PasswordVaultSettingsPreview from "./PasswordVaultSettingsPreview.svelte";

  type View = ComponentProps<typeof PasswordVaultSettingsPreview>;
  let {
    scope,
    entries,
    status,
    labels,
    reveal,
    onimport,
    onexport,
    onhealth,
    oncopyname,
    oncopy,
    onadd,
    ongenerate,
    actions,
  }: Pick<
    View,
    "entries" | "status" | "labels" | "onimport" | "onexport" | "onhealth" | "onadd" | "ongenerate"
  > & {
    /** Opaque native generation, renewed even on a return to the same profile. */
    scope: string | null;
    actions?: NonNullable<View["editor"]>["actions"];
    reveal: (scope: string, id: string) => Promise<Answer>;
    /** Native copies it; the password never comes here. */
    oncopy: (scope: string, id: string) => Promise<Answer>;
    oncopyname: (username: string) => Promise<boolean>;
  } = $props();

  const RETURN_MS = 1500;
  /** The focus may still move while windows close; a password waits for it to stay. */
  const SETTLED = 3;
  let generation = 0;
  let verification = $state<View["verification"]>("locked");
  let said = $state<string | null>(null);
  let revealed = $state.raw<View["revealed"]>(null);

  function hide() {
    generation++;
    revealed = null;
    said = null;
    verification = "locked";
  }

  /** Windows Hello's window may keep the focus a moment after it answered. */
  async function returned() {
    const until = performance.now() + RETURN_MS;
    let held = 0;
    while (!document.hidden && performance.now() < until) {
      held = document.hasFocus() ? held + 1 : 0;
      if (held === SETTLED) return true;
      await new Promise((resolve) => setTimeout(resolve, 40));
    }
    return false;
  }

  $effect.pre(() => {
    void scope;
    void status;
    void entries;
    hide();
    return hide;
  });

  async function request(id: string, ask: typeof reveal, show: boolean) {
    if (!scope || status !== "available" || verification === "verifying") return;
    const token = ++generation;
    const owner = scope;
    verification = "verifying";
    revealed = null;
    said = null;
    const answer = await Promise.resolve()
      .then(() => ask(owner, id))
      .catch((): Answer => ({ refused: labels.cancelled }));
    const current = () => token === generation && owner === scope && status === "available";
    if (!current()) return;
    // Only a password on screen needs the person in front of it.
    if (show && "value" in answer && !(await returned())) {
      if (current()) {
        hide();
        said = labels.away;
      }
      return;
    }
    if (!current()) return;
    verification = "locked";
    if ("refused" in answer) said = answer.refused;
    else if (show) revealed = { id, value: answer.value };
    else said = answer.value;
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
    {said}
    oncopyname={async (username) => {
      hide();
      const token = generation;
      const copied = await oncopyname(username);
      if (token === generation && copied) said = labels.copied;
    }}
    onreveal={(id) => request(id, reveal, true)}
    oncopy={(id) => request(id, oncopy, false)}
    onhide={hide}
    onimport={() => {
      hide();
      onimport();
    }}
    onexport={onexport &&
      (() => {
        hide();
        onexport();
      })}
    onhealth={() => {
      hide();
      onhealth();
    }}
    onadd={() => {
      hide();
      onadd();
    }}
    ongenerate={() => {
      hide();
      ongenerate();
    }}
  />
{/key}
