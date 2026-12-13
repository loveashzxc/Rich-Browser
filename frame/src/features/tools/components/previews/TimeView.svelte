<script lang="ts">
  import { FullScreenIcon, Settings01Icon } from "@hugeicons/core-free-icons";
  import type { ToolHostProps } from "$session/tool-drafts.svelte";
  import { commands } from "$shared/ipc/bindings";
  import { surface as browser } from "$domain/surface";
  import { tabs } from "$domain/tabs";
  import { loadTimePanel } from "$features/time";
  import Icon from "$shared/ui/Icon";
  import LazyView from "$shared/ui/LazyView";
  import * as m from "$shared/i18n/messages";
  import ToolFrame from "../ToolFrame.svelte";
  let props: ToolHostProps = $props();

  // The page is the same time in more depth, so the panel does not stay open
  // behind it.
  function expand() {
    void browser.open("time");
    props.onclose();
  }

  function settings() {
    void commands.runCommand("settings.focus");
    props.onclose();
  }
</script>

<ToolFrame
  {...props}
  caption={false}
  filters={[
    { value: "today", label: m.tool_today() },
    { value: "week", label: m.tool_time_week() },
  ]}
>
  {#snippet footer()}<div class="folio-actions">
      <button type="button" class="folio-action" onclick={settings}
        ><Icon icon={Settings01Icon} size={15} /><span>{m.time_settings()}</span></button
      ><button type="button" class="folio-action" onclick={expand}
        ><Icon icon={FullScreenIcon} size={15} /><span>{m.tool_open_full()}</span></button
      >
    </div>{/snippet}
  <LazyView
    loader={loadTimePanel}
    loadingLabel={m.panel_loading()}
    failureLabel={m.panel_load_failed()}
    retryLabel={m.panel_retry()}
    >{#snippet children(Panel)}<Panel
        profile={props.profile}
        span={props.state.filter === "week" ? "week" : "day"}
        privateWindow={tabs.profile()?.kind === "incognito"}
        onopen={expand}
      />{/snippet}</LazyView
  >
</ToolFrame>
