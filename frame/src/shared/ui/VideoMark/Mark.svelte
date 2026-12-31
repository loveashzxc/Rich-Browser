<script lang="ts">
  import { PictureInPictureOnIcon } from "@hugeicons/core-free-icons";
  import * as m from "$shared/i18n/messages";
  import Icon from "$shared/ui/Icon";

  let {
    badge = false,
  }: {
    /** A small raised disc on a mark's corner, where there is no row. */
    badge?: boolean;
  } = $props();
</script>

<!-- The tab whose video is in the window over other programs. -->
<span
  class="video-mark"
  data-badge={badge || undefined}
  role="img"
  title={m.video_window()}
  aria-label={m.video_window()}
>
  <Icon icon={PictureInPictureOnIcon} size={badge ? 10 : 14} />
</span>

<style>
  .video-mark {
    display: grid;
    flex: none;
    place-items: center;
    inline-size: 18px;
    block-size: 18px;
    color: var(--color-accent);
  }

  .video-mark[data-badge] {
    inline-size: 16px;
    block-size: 16px;
    border-radius: var(--radius-capsule);
    background: var(--color-float);
    box-shadow: var(--shadow-badge);
  }

  /* A tab this narrow has room for one mark, and a recording comes first. */
  @container (width < 84px) {
    .video-mark:not(:only-child) {
      display: none;
    }
  }
</style>
