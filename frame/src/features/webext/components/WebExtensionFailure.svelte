<script lang="ts">
  import { holdChromeModal } from "$domain/surface";
  import { webext } from "$domain/webext";
  import Button from "$shared/ui/Button";
  import ChromeDialog from "$shared/ui/ChromeDialog";
  import * as m from "$shared/i18n/messages";

  let failure = $derived(webext.error());
</script>

<!-- A failed install, removal or dropped file, wherever the browser is; the
     Extensions page and the review sheet say it themselves. -->
<ChromeDialog
  hold={holdChromeModal}
  bind:open={() => failure !== null, (open) => !open && webext.dismissError()}
  title={m.webext_page_title()}
  width={420}
>
  <p role="alert">{failure}</p>
  <footer>
    <Button variant="secondary" onclick={() => webext.dismissError()}>{m.image_text_close()}</Button
    >
  </footer>
</ChromeDialog>
