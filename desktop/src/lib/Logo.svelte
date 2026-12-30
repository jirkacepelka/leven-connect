<script lang="ts">
  let { size = 28 }: { size?: number } = $props();
</script>

<svg width={size} height={size} viewBox="0 0 64 64" aria-hidden="true">
  <rect width="64" height="64" rx="12" fill="#0f7a4d" />
  <path d="M21 21.5v13a8 8 0 0 0 8 8h14" fill="none" stroke="#fff" stroke-width="5" stroke-linecap="round" stroke-linejoin="round" />
  <circle cx="21" cy="21.5" r="5.2" fill="#fff" />
  <circle cx="43" cy="42.5" r="5.2" fill="#9cf5c4" />
</svg>
