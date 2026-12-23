<script lang="ts">
  import { oldPasswords } from "$domain/site-data";
  import * as notices from "$session/notice.svelte";
  import * as m from "$shared/i18n/messages";
  import Button from "$shared/ui/Button";
  import AccountDialog from "./account/AccountDialog.svelte";
  import OldPasswordsConfirm from "./OldPasswordsConfirm.svelte";

  /** Asked once for a profile that was there before Rich Browser kept its
   *  passwords. However it closes, it does not come back by itself. */
  let { profile, name }: { profile: string; name: string } = $props();

  let asking = $state(true);
  let confirming = $state(false);

  function answered(remove: boolean) {
    if (!asking) return;
    asking = false;
    void oldPasswords(profile, true);
    confirming = remove;
  }
</script>

<AccountDialog
  bind:open={() => asking, (open) => open || answered(false)}
  title={m.vault_ask_title()}
  description={m.vault_ask_body({ profile: name })}
>
  <footer>
    <Button onclick={() => answered(false)}>{m.vault_ask_later()}</Button>
    <Button variant="danger" onclick={() => answered(true)}>{m.vault_ask_now()}</Button>
  </footer>
</AccountDialog>
<OldPasswordsConfirm
  bind:open={confirming}
  {profile}
  {name}
  ondeleted={() => notices.show(m.vault_old_deleted(), "data")}
/>
