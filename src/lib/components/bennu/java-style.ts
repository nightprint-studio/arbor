/**
 * Settings › Java › Code Style as the frontend generators read it — Generate, the Picus entity.
 *
 * One reader so the two cannot pick different fields. Call it inside a `$derived` (or an effect) to
 * follow the settings as they change.
 */

import { bennuSettingsStore } from '$lib/stores/bennu/settings.svelte';
import type { JavaStyle } from './java-generate';

export function currentJavaStyle(): JavaStyle {
  return {
    finalParams: bennuSettingsStore.finalParams,
    spaceInBraces: bennuSettingsStore.spaceInBraces,
    blankLineBetweenMembers: bennuSettingsStore.blankLineBetweenMembers,
  };
}
