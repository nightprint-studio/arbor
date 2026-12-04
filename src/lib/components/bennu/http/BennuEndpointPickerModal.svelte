<script lang="ts">
  /**
   * BennuEndpointPickerModal — "which endpoint?", for a request written into a `.http` file from a Spring handler.
   * The shared Navigate-to overlay over the project's detected endpoints: type to filter by path, controller or
   * handler, ↑↓ to move, Enter to take it. Nothing is written here; the editor gets the endpoint back.
   */
  import { Globe } from 'lucide-svelte';
  import NavigateTo, { type NavigateCategory, type NavigateItem } from '$lib/components/shared/navigate/NavigateTo.svelte';
  import { projectStore } from '$lib/stores/bennu/project.svelte';
  import { endpointsDetected } from '$lib/ipc/hirundo';
  import type { DetectedEndpoint } from '$lib/types/hirundo';

  interface Props {
    onPick: (endpoint: DetectedEndpoint) => void;
    onClose: () => void;
  }
  let { onPick, onClose }: Props = $props();

  const verb = (e: DetectedEndpoint) => (e.methods.length ? e.methods.map((m) => m.toUpperCase()).join('|') : 'ANY');

  const categories: NavigateCategory[] = [
    {
      id: 'endpoints',
      label: 'Endpoints',
      emptyMessage: 'No Spring endpoints found in this project.',
      items: async (): Promise<NavigateItem[]> => {
        const root = projectStore.project?.root;
        if (!root) return [];
        const found = await endpointsDetected(root);
        return found.map((e) => ({
          id: e.id,
          name: `${verb(e)} ${e.path}`,
          detail: `${e.controller}.${e.handler}`,
          icon: Globe,
          tag: e.return_type || undefined,
          onOpen: () => onPick(e),
        }));
      },
    },
  ];
</script>

<NavigateTo {categories} initialCategory="endpoints" title="Request from endpoint" {onClose} />
