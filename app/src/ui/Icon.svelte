<script module lang="ts">
  const SHAPES = {
    side: '<rect x="2" y="3" width="14" height="12" rx="2.500"/><path d="M7 3v12"/>',
    close: '<path d="M5 5l8 8M13 5l-8 8"/>',
    plus: '<path d="M9 3.500v11M3.500 9h11"/>',
    radar: '<path d="M2 13a7 7 0 0 1 14 0M5.500 13a3.500 3.500 0 0 1 7 0M9 13l4-6"/>',
    plot: '<path d="M2.500 3v12h13M5 11.500l3-4 3 2 4-5"/>',
    serial: '<rect x="2" y="3" width="14" height="12" rx="2.500"/><path d="M5.500 7l2 2-2 2M9.500 11h3"/>',
    pins: '<rect x="5" y="5" width="8" height="8" rx="1.500"/><path d="M7 5V2.500M11 5V2.500M7 15.500V13M11 15.500V13M5 7H2.500M5 11H2.500M15.500 7H13M15.500 11H13"/>',
    output: '<path d="M3 4.500h12M3 9h8M3 13.500h10"/>',
    file: '<path d="M4 2.500h6l4 4v9H4zM10 2.500v4h4"/>',
    folder: '<path d="M2.500 4.500h4.500l1.500 2h7v7.500h-13z"/>',
    run: '<path d="M5.500 3.500l8.500 5.500-8.500 5.500z"/>',
    check: '<path d="M3.500 9.500l3.500 3.500 7.500-8"/>',
    board: '<rect x="2.500" y="4" width="13" height="10" rx="2"/><path d="M6 7.500h3M6 10.500h6"/>',
    back: '<path d="M3.500 5.500v4h4M3.900 9.300A5.500 5.500 0 1 1 5 13"/>',
    out: '<path d="M7.500 3.500h-4v11h11v-4M10.500 3h4.500v4.500M15 3L8.500 9.500"/>',
    more: '<path d="M4.500 9h.01M9 9h.01M13.500 9h.01" stroke-width="2.400"/>',
    settings: '<path d="M2.500 5.500h7M13.500 5.500h2M2.500 12.500h2M8.500 12.500h7"/><circle cx="11.500" cy="5.500" r="2"/><circle cx="6.500" cy="12.500" r="2"/>',
    packages: '<path d="M2.500 5.500L9 2.500l6.500 3v7L9 15.500l-6.500-3zM2.500 5.500L9 8.500l6.500-3M9 8.500v7"/>',
    panels: '<rect x="2.500" y="3" width="5.500" height="5.500" rx="1.500"/><rect x="10" y="3" width="5.500" height="5.500" rx="1.500"/><rect x="2.500" y="10" width="5.500" height="5" rx="1.500"/><path d="M12.750 10v5M10.250 12.500h5"/>',
    memory: '<path d="M3 15V9.500M7 15V3M11 15V7M15 15v-3.500" stroke-width="2.200"/>',
    down: '<path d="M4.500 7l4.500 4.500L13.500 7"/>',
  };
  export type IconName = keyof typeof SHAPES;
</script>

<script lang="ts">
  let { name }: { name: IconName } = $props();
</script>

<svg class="i" viewBox="0 0 18 18" aria-hidden="true">{@html SHAPES[name]}</svg>
