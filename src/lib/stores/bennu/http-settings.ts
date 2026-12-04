/**
 * What a `.http` buffer shows: the request blocks, the URL colours, the resolved URL after a request line and each
 * of the rows above a request. Kept apart from the settings store like the other groups: read, written and reset
 * together, and the mapping to and from the config is pure.
 */

import type { BennuConfig } from '$lib/ipc/bennu/config';

export interface HttpSettings {
  /** A request block is tinted by its verb. */
  tint: boolean;
  /** The URL is coloured part by part, and the variables wherever they are. */
  urlColors: boolean;
  /** The URL a request resolves to, after its line. */
  resolvedUrl: boolean;
  lensRun: boolean;
  lensCurl: boolean;
  lensController: boolean;
  lensUsages: boolean;
  lensAnswer: boolean;
}

export const HTTP_DEFAULTS: Readonly<HttpSettings> = {
  tint: true,
  urlColors: true,
  resolvedUrl: true,
  lensRun: true,
  lensCurl: true,
  lensController: true,
  lensUsages: true,
  lensAnswer: true,
};

export type HttpConfigFields = Pick<
  BennuConfig,
  'http_tint' | 'http_url_colors' | 'http_resolved_url' | 'http_lens_run' | 'http_lens_curl' | 'http_lens_controller' | 'http_lens_usages' | 'http_lens_answer'
>;

export function httpFromConfig(cfg: Partial<HttpConfigFields>): HttpSettings {
  return {
    tint: cfg.http_tint ?? HTTP_DEFAULTS.tint,
    urlColors: cfg.http_url_colors ?? HTTP_DEFAULTS.urlColors,
    resolvedUrl: cfg.http_resolved_url ?? HTTP_DEFAULTS.resolvedUrl,
    lensRun: cfg.http_lens_run ?? HTTP_DEFAULTS.lensRun,
    lensCurl: cfg.http_lens_curl ?? HTTP_DEFAULTS.lensCurl,
    lensController: cfg.http_lens_controller ?? HTTP_DEFAULTS.lensController,
    lensUsages: cfg.http_lens_usages ?? HTTP_DEFAULTS.lensUsages,
    lensAnswer: cfg.http_lens_answer ?? HTTP_DEFAULTS.lensAnswer,
  };
}

export function httpToConfig(s: HttpSettings): HttpConfigFields {
  return {
    http_tint: s.tint,
    http_url_colors: s.urlColors,
    http_resolved_url: s.resolvedUrl,
    http_lens_run: s.lensRun,
    http_lens_curl: s.lensCurl,
    http_lens_controller: s.lensController,
    http_lens_usages: s.lensUsages,
    http_lens_answer: s.lensAnswer,
  };
}
