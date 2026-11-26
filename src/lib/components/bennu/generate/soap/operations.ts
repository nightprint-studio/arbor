/**
 * What the SOAP generator's source pane does with a WSDL's operations, kept out of the components so it
 * can be tested: narrowing the list as you type, saying what an operation takes and answers with, and
 * turning the address a WSDL was fetched from into the address to call.
 */
import type { WsdlOperation } from '$lib/ipc/bennu/soap';

/** Where the service is described: the running service's address, a pasted WSDL, a pasted envelope. */
export type SourceTab = 'url' | 'wsdl' | 'envelope';

/** The operations that match every word of `query`, in the order the WSDL lists them. A word matches the
 *  operation's name, its SOAPAction or the elements it carries — whichever the reader remembers. */
export function filterOperations(operations: readonly WsdlOperation[], query: string): WsdlOperation[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return [...operations];
  return operations.filter((op) => {
    const haystack = [op.name, op.action, op.input ?? '', op.output ?? ''].join(' ').toLowerCase();
    return words.every((w) => haystack.includes(w));
  });
}

/** The second line of an operation's row: `GetWeather → GetWeatherResponse`, or why it cannot be picked. */
export function operationDetail(op: WsdlOperation): string {
  if (!op.modelled) return 'no request element — paste an envelope instead';
  return op.output ? `${op.input} → ${op.output}` : `${op.input}`;
}

/** The operation to select after the list changed: the current one when it is still there, else the
 *  first one a request can be written for, else nothing. */
export function operationToKeep(operations: readonly WsdlOperation[], current: string): string {
  if (operations.some((op) => op.name === current && op.modelled)) return current;
  return operations.find((op) => op.modelled)?.name ?? '';
}

/** The next operation in `operations` from `current`, stepping over the ones that cannot be picked and
 *  stopping at either end. `delta` is 1 for down, -1 for up. */
export function stepOperation(operations: readonly WsdlOperation[], current: string, delta: 1 | -1): string {
  const pickable = operations.filter((op) => op.modelled);
  if (pickable.length === 0) return current;
  const at = pickable.findIndex((op) => op.name === current);
  const next = at < 0 ? (delta === 1 ? 0 : pickable.length - 1) : Math.min(pickable.length - 1, Math.max(0, at + delta));
  return pickable[next].name;
}

/** The address a WSDL fetched from `fetched` describes a service at: the same address without `?wsdl`. */
export function endpointOf(fetched: string): string {
  return fetched.replace(/\?wsdl$/i, '');
}
