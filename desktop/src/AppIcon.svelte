<script lang="ts">
  import mark from "./assets/appcord-mark.svg";
  export let id: string;
  export let name: string;
  export let src: string | null | undefined = null;
  export let size: "small" | "large" = "small";

  // Use the exact icon URL provided by the same Rust resolver that builds
  // Discord's activity payload. An absent or disabled icon must NOT trigger
  // any separate network lookup from the dashboard.
  let attempt = 0;
  let lastSource = "";
  $: if ((src ?? "") !== lastSource) {
    lastSource = src ?? "";
    attempt = 0;
  }
  $: selected = attempt === 0 && src?.startsWith("https://") ? src : null;
  // Never display a placeholder letter where a usable AppCord mark exists.

  function nextImage() { attempt += 1; }
</script>

<div class:large={size === "large"} class="app-icon" aria-label={name} title={name}>
  {#if selected}
    {#key selected}
      <img src={selected} alt="" referrerpolicy="no-referrer" on:error={nextImage} />
    {/key}
  {:else}
    <img src={mark} alt="" class="fallback-icon" />
  {/if}
</div>

<style>
  .app-icon { width: 38px; height: 38px; flex: none; display: grid; place-items: center; border: 1px solid rgba(255,255,255,.08); border-radius: 11px; background: #1c2336; color: #c5c9ff; overflow: hidden; font-size: 12px; font-weight: 700; }
  .app-icon.large { width: 56px; height: 56px; border-radius: 15px; font-size: 16px; }
  img { display: block; width: 100%; height: 100%; object-fit: contain; padding: 3px; }
  .fallback-icon { padding: 0; }

</style>
