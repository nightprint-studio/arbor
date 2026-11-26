/**
 * The SOAP generator's source: the WSDL (typed, pasted or fetched from the running service), what it
 * holds, and what the request says. Everything the first pane shows and the options pane reads is
 * asked for here, once, so the two cannot disagree about which operation is selected.
 *
 * Create it while a component initialises: it owns the `$effect`s that ask the backend again when the
 * WSDL or the request changes. `options` returns the generator session's live options, which it writes
 * to — the fetched text, the endpoint taken from the address, the operation kept valid.
 */
import {
  fetchWsdl,
  requestInfo,
  wsdlInfo,
  type RequestInfo,
  type WsdlInfo,
} from '$lib/ipc/bennu/soap';
import { endpointOf, operationToKeep } from './operations';

/** The options of the SOAP generator the source reads and writes. */
export interface SoapSourceOptions {
  envelope: string;
  wsdl: string;
  endpoint: string;
  from_wsdl: boolean;
  operation: string;
  soap12: boolean;
}

const DEBOUNCE_MS = 250;

export function createSoapSource(options: () => SoapSourceOptions) {
  let url = $state('');
  let fetching = $state(false);
  let fetchError = $state('');
  let info = $state<WsdlInfo | null>(null);
  let infoError = $state('');
  let request = $state<RequestInfo | null>(null);
  let requestError = $state('');

  async function fetchFromUrl() {
    if (!url.trim() || fetching) return;
    fetching = true;
    fetchError = '';
    try {
      const got = await fetchWsdl(url);
      const o = options();
      o.wsdl = got.text;
      // The address the service answered from is the one to call, unless one was typed.
      if (!o.endpoint.trim()) o.endpoint = endpointOf(got.url);
    } catch (e) {
      fetchError = String(e);
    } finally {
      fetching = false;
    }
  }

  // What the WSDL holds, asked again whenever it changes — the operations to pick from.
  $effect(() => {
    const text = options().wsdl;
    if (!text?.trim()) {
      info = null;
      infoError = '';
      return;
    }
    let current = true;
    const timer = setTimeout(() => {
      wsdlInfo(text)
        .then((i) => { if (current) { info = i; infoError = ''; } })
        .catch((e) => { if (current) { info = null; infoError = String(e); } });
    }, DEBOUNCE_MS);
    return () => { current = false; clearTimeout(timer); };
  });

  // The operation the request is written for stays one the WSDL has.
  $effect(() => {
    const o = options();
    if (!o.from_wsdl || !info?.operations.length) return;
    const keep = operationToKeep(info.operations, o.operation);
    if (keep !== o.operation) o.operation = keep;
  });

  // What the request says, for the table of values: asked again as the envelope, the WSDL or the
  // operation changes. A half-typed envelope is not an error worth shouting about — it is "not yet".
  $effect(() => {
    const o = options();
    const source = {
      envelope: o.envelope,
      wsdl: o.wsdl,
      from_wsdl: o.from_wsdl,
      operation: o.operation,
      soap12: o.soap12,
    };
    let current = true;
    const timer = setTimeout(() => {
      requestInfo(source)
        .then((r) => { if (current) { request = r; requestError = ''; } })
        .catch((e) => { if (current) { request = null; requestError = String(e); } });
    }, DEBOUNCE_MS);
    return () => { current = false; clearTimeout(timer); };
  });

  return {
    get url() { return url; },
    set url(v: string) { url = v; },
    get fetching() { return fetching; },
    get fetchError() { return fetchError; },
    /** What the WSDL holds; null when there is none or it could not be read. */
    get info() { return info; },
    /** Why the WSDL could not be read, when there is one and it could not. */
    get infoError() { return infoError; },
    /** What the request says; null until it can be read. */
    get request() { return request; },
    get requestError() { return requestError; },
    fetchFromUrl,
  };
}

export type SoapSource = ReturnType<typeof createSoapSource>;
