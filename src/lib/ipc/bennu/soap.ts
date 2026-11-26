/**
 * The SOAP generator's two helpers: getting a WSDL from a running service, and describing one for the form.
 * The generation itself goes through the generic generator verbs — these exist because a form cannot offer
 * "pick an operation" before it knows what the WSDL holds, and cannot fetch a URL from a webview.
 */

import { bennu } from '../rpc';

export interface FetchedWsdl {
  text: string;
  /** Where it came from after redirects. */
  url: string;
}

export interface WsdlOperation {
  name: string;
  action: string;
  /** Has a schema element for its request — a request can be written from it. */
  modelled: boolean;
  /** The schema elements its request and its response carry; null when the message is not element-typed. */
  input: string | null;
  output: string | null;
}

export interface WsdlInfo {
  target_namespace: string;
  address: string | null;
  service: string | null;
  port: string | null;
  operations: WsdlOperation[];
  /** Types the schema names and does not define (an import that was not followed). */
  unresolved: string[];
}

/** GET a WSDL from the address of a running service. Wire: `bennu_soap_fetch_wsdl`. */
export function fetchWsdl(url: string): Promise<FetchedWsdl> {
  return bennu('bennu_soap_fetch_wsdl', { args: { url } });
}

/** What a WSDL offers: its operations and where the service is. Wire: `bennu_soap_wsdl_info`. */
export function wsdlInfo(wsdl: string): Promise<WsdlInfo> {
  return bennu('bennu_soap_wsdl_info', { args: { wsdl } });
}

/** One value of the request: an argument of the generated call. */
export interface RequestValue {
  /** The Java variable. */
  name: string;
  /** The element it is the text of. */
  element: string;
  sample: string;
}

export interface RequestInfo {
  operation: string;
  namespace: string;
  /** `1.1` | `1.2` */
  version: string;
  values: RequestValue[];
}

export interface RequestSource {
  envelope: string;
  wsdl: string;
  from_wsdl: boolean;
  operation: string;
  soap12: boolean;
}

/** What the request says — operation, SOAP version and every value in it. Wire: `bennu_soap_request_info`. */
export function requestInfo(source: RequestSource): Promise<RequestInfo> {
  return bennu('bennu_soap_request_info', { args: source });
}
