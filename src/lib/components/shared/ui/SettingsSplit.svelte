<script lang="ts">
  /**
   * A settings page whose switches have a picture: the options on the left, the preview beside them.
   *
   * What a switch does to the text is the answer to "should I turn it on", and an answer at the bottom
   * of a long page is an answer nobody scrolls to. So when the page is wide enough the preview stands
   * beside the options and **stays in view** while they scroll; when it is not, it follows them.
   *
   * It is the page's own width that decides, not the window's: a settings page lives in a pane whose
   * width is the modal's minus its navigation, which is what a container query reads.
   */
  import type { Snippet } from 'svelte';

  interface Props {
    /** The options. */
    children: Snippet;
    /** The preview — usually a `.card` with a title and the sample. */
    preview: Snippet;
  }

  let { children, preview }: Props = $props();
</script>

<div class="ss-host">
  <div class="ss">
    <div class="ss-options">{@render children()}</div>
    <aside class="ss-preview">{@render preview()}</aside>
  </div>
</div>

<style>
  .ss-host { container-type: inline-size; }
  .ss { display: flex; flex-direction: column; gap: 0; }
  .ss-options, .ss-preview { min-width: 0; }

  @container (min-width: 760px) {
    .ss {
      display: grid;
      grid-template-columns: minmax(0, 1.1fr) minmax(300px, 0.9fr);
      gap: 12px;
      align-items: start;
    }
    /* Pinned to the top of the scrolling page, so the sample is on screen whichever option is being changed. */
    .ss-preview { position: sticky; top: 0; }
  }
</style>
