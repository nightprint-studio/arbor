/** Mock answers for the "bennu" area — see fixtures/index.ts. Keys: Tauri command, or `program.method` for rpc. */
import type { FixtureHandler } from './index';
import { DEFAULT_FORMAT_STYLE, effectiveStyle } from '$lib/components/bennu/format-layers';
import type { FormatPatch } from '$lib/types/bennu-format';

const vp = (type_name: string, label: string, params: [string, string, boolean][] = [], is_field = true) => ({
  type_name, label, is_field,
  params: params.map(([name, kind, required]) => ({ name, kind, required })),
});

const BASE = 'demo://GestionaleAtti';
const classes = [
  ['core', 'model', 'Bando', 'class'], ['core', 'model', 'Allegato', 'class'], ['core', 'model', 'StatoBando', 'enum'],
  ['core', 'service', 'BandoService', 'interface'], ['core', 'service', 'BandoServiceImpl', 'class'],
  ['core', 'dao', 'BandoDao', 'interface'], ['core', 'dao', 'BandoDaoImpl', 'class'],
  ['web', 'action', 'BandoAction', 'class'], ['web', 'action', 'LoginAction', 'class'],
  ['batch', '', 'ChiusuraScaduti', 'class'],
] as const;
const CLASS_INDEX = classes.map(([mod, pkg, simple, kind], i) => ({
  fqcn: `it.comune.gestionale.${mod === 'batch' ? 'batch' : `${mod}.${pkg}`}.${simple}`,
  simple,
  file: `${BASE}/${mod}/src/main/java/it/comune/gestionale/${mod === 'batch' ? 'batch' : `${mod}/${pkg}`}/${simple}.java`,
  line: 12 + i, kind,
}));

const node = (id: string, kind: string, layer: number, dependents: number, dependencies: number, external: number, reach: number, impact: number) => ({
  id, name: id, manifest: `${BASE}/${id === 'gestionale-parent' ? '' : `${id.replace('gestionale-', '')}/`}pom.xml`,
  kind, layer, dependents, dependencies, external, reach, impact, in_cycle: false,
});
const edge = (from: number, to: number, scope = 'compile') => ({ from, to, scope, optional: false, condition: '', in_cycle: false, structural: true });

const entity = (simple: string, table: string, props: [string, string][], has_repository = true) => ({
  fqcn: `it.comune.gestionale.core.model.${simple}`, simple, file: `${BASE}/core/src/main/java/it/comune/gestionale/core/model/${simple}.java`,
  kind: 'entity', table, has_repository, properties: props.map(([path, type_text]) => ({ path, type_text })),
});

const NOW = Math.floor(Date.now() / 1000);
const rev = (id: string, ago: number, kind: string, size: number, extra: Record<string, unknown> = {}) => ({ id, at: (NOW - ago) * 1000, kind, size, blob: id, ...extra });
const javaRules = { type: 'PascalCase', method: 'camelCase', field: 'camelCase', constant: 'UPPER_SNAKE_CASE', parameter: 'camelCase', local: 'camelCase', package: 'any' };
const emptyNaming = { enabled: false, inherit: true, ignore: [], rules: {}, overrides: [] };
const javaNaming = { enabled: true, inherit: true, ignore: ['**/generated/**'], rules: { java: javaRules }, overrides: [] };

/**
 * A stand-in for the Java formatter, enough for the settings page to show a believable preview
 * offline: it re-indents by brace depth with the style's indent unit and caps blank lines.
 */
function fakeFormat(src: string, style: { indent_width?: number; use_tabs?: boolean; max_blank_lines?: number }): string {
  const unit = style.use_tabs ? '\t' : ' '.repeat(style.indent_width ?? 4);
  const maxBlank = style.max_blank_lines ?? 1;
  const out: string[] = [];
  let depth = 0, blanks = 0, caseBody = 0;
  for (const raw of src.split('\n')) {
    const line = raw.trim();
    if (!line) { if (++blanks <= maxBlank) out.push(''); continue; }
    blanks = 0;
    if (line.startsWith('}')) caseBody = 0;
    const isCase = /^(case .*|default):$/.test(line);
    const level = Math.max(0, depth - (/^[})\]]/.test(line) ? 1 : 0)) + (isCase ? 0 : caseBody);
    out.push(unit.repeat(level) + (line.startsWith('*') ? ' ' : '') + line);
    depth += (line.match(/{/g)?.length ?? 0) - (line.match(/}/g)?.length ?? 0);
    if (isCase) caseBody = 1;
  }
  return out.join('\n');
}

const FORMAT_GLOBAL = { ...DEFAULT_FORMAT_STYLE };
const FORMAT_PROJECT: FormatPatch = { line_width: 100, wrap_chain: 'chop' };
const FORMAT_EDITORCONFIG: FormatPatch = { indent_width: 2 };
const FORMAT_DETECTED: FormatPatch = { brace_method: 'next_line' };

/** The «Short commands» window: neutral words (Order, Customer, Message) from every source, rules with one line not
 *  understood, a family of templates, three candidates, probes of every verdict. */
const COMMAND_WORDS = [
  { word: 'cerca', meaning: 'find', source: 'bennu' },
  { word: 'trova', meaning: 'find', source: 'bennu' },
  { word: 'conta', meaning: 'count', source: 'bennu' },
  { word: 'ordina', meaning: 'sort', source: 'bennu' },
  { word: 'svuota', meaning: 'clear', source: 'bennu' },
  { word: 'fattura', meaning: 'Invoice', source: 'project' },
  { word: 'archivio', meaning: 'OrderArchiveService', source: 'project' },
  { word: 'messaggio', meaning: 'Message', source: 'profile' },
  { word: 'bozza', meaning: 'OrderState.DRAFT', source: 'learned' },
  { word: 'spedito', meaning: 'OrderState.SHIPPED', source: 'learned' },
  { word: 'pratica', meaning: 'Order', source: 'rules' },
  { word: 'cliente', meaning: 'Customer', source: 'docs' },
];
const COMMAND_RULES_PROJECT = [
  '# Orders', 'pratica è Order', 'OrderArchiveService solo con archiviate', 'per ordini usa OrderQueryService',
  'per ordini non usare OrderArchiveService.search', 'ordine è singolare', 'ignora subito', 'quando bozza allora DRAFT', '',
].join('\n');
const COMMAND_RULES_PROFILE = 'dati è plurale\nignora qui\n';
const COMMAND_RULE_LINES = [
  { line: '# Orders', kind: 'comment', read: '' },
  { line: 'pratica è Order', kind: 'means', read: '«pratica» vuol dire Order' },
  { line: 'OrderArchiveService solo con archiviate', kind: 'requires', read: 'OrderArchiveService solo se il comando dice «archiviate»' },
  { line: 'per ordini usa OrderQueryService', kind: 'prefers', read: 'quando il comando dice «ordini», prima OrderQueryService' },
  { line: 'per ordini non usare OrderArchiveService.search', kind: 'avoids', read: 'quando il comando dice «ordini», mai OrderArchiveService.search' },
  { line: 'ordine è singolare', kind: 'number', read: '«ordine» è uno solo' },
  { line: 'ignora subito', kind: 'filler', read: '«subito» non conta' },
  { line: 'quando bozza allora DRAFT', kind: 'unknown', read: '' },
  { line: 'dati è plurale', kind: 'number', read: '«dati» è una lista' },
  { line: 'ignora qui', kind: 'filler', read: '«qui» non conta' },
];
const SORT_HELPER = 'private static <T> List<T> ⦃name⦄(List<T> items, Comparator<? super T> order) {\n    List<T> out = new ArrayList<>(items);\n    out.sort(order);\n    return out;\n}\n';
const COMMAND_TEMPLATES = [
  { id: 'find.by_filter', family: 'find', words: ['cerca', 'trova'], keys: [['shape', 'builder']], text: '⦃holder⦄.⦃method⦄(⦃Filter⦄.builder()\n    .⦃field⦄(exact(⦃value⦄))\n    .build())', source: 'project', overrides: true },
  { id: 'find.by_field', family: 'find', words: ['cerca', 'trova'], keys: [], text: '⦃holder⦄.⦃method⦄(⦃value⦄)', source: 'bennu', overrides: false },
  { id: 'count.by_field', family: '', words: ['conta'], keys: [], text: '⦃holder⦄.count(⦃Filter⦄.builder().⦃field⦄(⦃value⦄).build())', source: 'bennu', overrides: false },
  { id: 'sort.helper.merge', family: 'sort.helper', words: ['merge', 'mergesort'], keys: [['name', 'mergeSort']], text: SORT_HELPER, source: 'bennu', overrides: false },
  { id: 'sort.helper.heap', family: 'sort.helper', words: ['heap', 'heapsort'], keys: [['name', 'heapSort']], text: SORT_HELPER, source: 'project', overrides: false },
  { id: 'list.clear', family: '', words: ['svuota', 'clear'], keys: [], text: '⦃list⦄.clear();\n', source: 'profile', overrides: true },
];

/** «From your project»: the calls the project makes on a field with values as arguments, most written first. */
const mined = (receiver: string, method: string, slots: [string, string][], text: string, count: number, files: string[], seen: string[][], over: Record<string, unknown> = {}) => ({
  receiver, method, slots, text, count, files, file_count: files.length, tests_only: false, declared: false,
  seen, seen_in_tests: slots.map(() => []), test_words: [], ...over,
});
const COMMAND_PROJECT_TEMPLATES = [
  mined('demo.shop.service.OrderService', 'search', [['state', 'OrderState']], '⦃r⦄.search(OrderFilter.builder().state(exact(OrderState.⦃n⦄)).build())', 18,
    ['src/main/java/demo/shop/web/OrderController.java', 'src/main/java/demo/shop/job/OrderReportJob.java', 'src/main/java/demo/shop/service/InvoiceService.java'],
    [['DRAFT', 'CONFIRMED', 'SHIPPED']], { file_count: 7, seen_in_tests: [['DRAFT']], test_words: ['should', 'find', 'drafts'] }),
  mined('demo.shop.service.CustomerService', 'count', [['active', 'boolean']], '⦃r⦄.count(CustomerFilter.builder().active(⦃n⦄).build())', 9,
    ['src/main/java/demo/shop/web/CustomerController.java', 'src/main/java/demo/shop/job/CustomerDigestJob.java'], [['true']]),
  mined('demo.shop.service.OrderQueryService', 'findByState', [['state', 'OrderState']], '⦃r⦄.findByState(OrderState.⦃n⦄)', 6,
    ['src/main/java/demo/shop/web/OrderController.java'], [['CONFIRMED']]),
  mined('demo.shop.service.MessageService', 'send', [['template', 'String'], ['channel', 'Channel']], '⦃r⦄.send(⦃n⦄, Channel.⦃n⦄)', 4,
    ['src/main/java/demo/shop/service/OrderMailer.java'], [['"order-confirmed"'], ['EMAIL']]),
  mined('demo.shop.service.OrderService', 'findByCode', [['code', 'String']], '⦃r⦄.findByCode(⦃n⦄)', 3,
    ['src/test/java/demo/shop/service/OrderServiceTest.java'], [[]], { tests_only: true, seen_in_tests: [['"A12"', '"B07"']], test_words: ['codice'] }),
];

/** The Reasoning and Why tabs: Bennu's weights, a few learned ones, three candidates and four set aside. */
const COMMAND_FEATURES = ['preferred', 'at_hand', 'used', 'related', 'named', 'method_said', 'project', 'declared', 'kept', 'calls', 'name_fit', 'arity', 'lemma_said', 'verb_fit', 'number_fit', 'type_fit', 'unsaid'];
const BENNU_WEIGHTS = [100, 30, 6, 4, 2.5, 1.5, 1, -1, 1, 0.3, 0.2, -0.05, 0, 0, 0, 12, -5];
const feats = (values: number[]) => COMMAND_FEATURES.map((name, i) => ({ name, value: values[i] ?? 0, contribution: (values[i] ?? 0) * BENNU_WEIGHTS[i] }));
const COMMAND_MEASURE = (right: number) => ({
  n: 212, right, asked: 30, silent: 19, wrong: 212 - right - 49,
  misses: [
    { command: 'conta clienti attivi', want: 'CustomerService.count', got: 'CustomerService.search' },
    { command: 'trova ordine con codice A12', want: 'OrderService.findByCode', got: '' },
    { command: 'cerca ordini confermati', want: 'OrderService.search', got: 'OrderQueryService.findByState' },
  ],
});
const ORDER_SEARCH = 'orderService.search(OrderFilter.builder().state(exact(OrderState.DRAFT)).build())';
const COMMAND_READING = [
  { text: 'cerca', role: 'verb', note: 'find' },
  { text: 'subito', role: 'unknown' },
  { text: 'ordini', role: 'entity', note: 'Order', number: 'plurale' },
  { text: 'in', role: 'filler' },
  { text: 'stato', role: 'field', note: 'state', number: 'singolare' },
  { text: 'bozza', role: 'value', note: 'OrderState.DRAFT' },
];

/** «Not this one, because…» read like a command: a word that names the call and the command did not say teaches when
 *  the call is used; nothing naming it teaches nothing. */
function commandReasonFixture(p: Record<string, any>) {
  const reason = String(p.args?.reason ?? '').toLowerCase();
  const label = String(p.args?.label ?? '');
  const type = label.includes('.') ? label.slice(0, label.lastIndexOf('.')) : label;
  const words = reason.split(/\s+/).filter(Boolean).map((text) => {
    if (text === 'non' || text === 'no') return { text, role: 'neg' };
    if (/^archiviat[eio]$/.test(text) && type.includes('Archive')) return { text, role: 'names', note: `${type} / ARCHIVED` };
    if (/^(le|la|il|i|gli|ho|chiesto|volevo)$/.test(text)) return { text, role: 'filler' };
    return { text, role: 'unknown' };
  });
  const named = words.find((w) => w.role === 'names');
  return named
    ? { words, rule: `${type} solo con ${named.text}`, explain: `«${named.text}» names this call (${named.note}) and the command did not say it: use it only when the command says «${named.text}».` }
    : { words, rule: null, explain: `nothing in it names ${label}.` };
}

export const bennuFixtures: Record<string, FixtureHandler> = {
  'bennu.bennu_command_tuning': {
    project: { weights: null, tie_margin: 1, min_confidence: 0.6 }, profile: null,
    effective: { weights: null, tie_margin: 1, min_confidence: 0.6 },
    features: COMMAND_FEATURES, bennu_weights: BENNU_WEIGHTS,
    learned_enabled: true, learned_examples: 14, learned_weights: [100, 34, 6, 4, 2.5, 2, 1.4, -1.2, 1, 0.3, 0.2, -0.05], learned_agreement: 11,
  },
  'bennu.bennu_command_tuning_save': null,
  'bennu.bennu_command_learned_weights': null,
  'bennu.bennu_command_measure': (p) => ({ current: COMMAND_MEASURE(150), candidate: p.args?.tuning ? COMMAND_MEASURE(157) : null }),
  'bennu.bennu_command_explain': {
    candidates: [
      { label: 'OrderService.search', code: ORDER_SEARCH, score: 37.5, confidence: 0.62, written: true, features: feats([0, 1, 1, 1, 1, 0, 0.8, 0, 1, 2, 1, 1]) },
      { label: 'OrderQueryService.findByState', code: 'orderQueryService.findByState(OrderState.DRAFT)', score: 16.4, confidence: 0.27, written: true, features: feats([0, 0, 1, 1, 1, 0, 0.4, 0, 0, 1, 1, 1]) },
      { label: 'OrderArchiveService.search', code: ORDER_SEARCH.replace('orderService', 'orderArchiveService'), score: 6.7, confidence: 0.11, written: false, features: feats([0, 0, 1, 1, 1, 0, 0, 1, 0, 0, 1, 1]) },
    ],
    rejected: [
      { label: 'OrderService.count', why: 'the verb says another action' },
      { label: 'OrderService.searchPage', why: 'takes a page and the command does not ask for one' },
      { label: 'CustomerService.search', why: 'its subject is Customer; the command says «ordini»' },
      { label: 'InvoiceService.findByState', why: '«bozza» is not a value of «state»' },
    ],
    weights: BENNU_WEIGHTS,
    custom: false,
    reading: COMMAND_READING,
  },
  'bennu.bennu_command_reason': (p) => commandReasonFixture(p),
  'bennu.bennu_command_rule_add': (p) => {
    const line = String(p.args?.line ?? '').trim();
    const known = COMMAND_RULE_LINES.find((r) => r.line === line);
    if (known) return known;
    if (/ è (singolare|plurale)$/.test(line)) return { line, kind: 'number', read: line };
    if (/^ignora /.test(line)) return { line, kind: 'filler', read: line };
    if (/ solo con /.test(line)) return { line, kind: 'requires', read: line };
    if (/^per .+ non usare /.test(line)) return { line, kind: 'avoids', read: line };
    if (/ è /.test(line)) return { line, kind: 'means', read: line };
    throw new Error(`«${line}» is not a rule`);
  },
  'bennu.bennu_command_inspect': (p) => (String(p.args?.name ?? '').includes('nothing') ? null : {
    receiver: 'demo.shop.service.OrderService', method: 'search', does: ['absent.throw', 'stream.filter', 'stream.close.list'],
    also: ['demo.shop.service.OrderArchiveService.search', 'demo.shop.service.CustomerService.search'],
    declared: [['OrderFilter filter', 'List<Order>'], ['OrderFilter filter, PageRequest page', 'Page<Order>']],
    action: 'find', subject: ['order'], held_by: ['OrderController', 'OrderReportJob', 'demo.shop.service.InvoiceService'],
    slots: [
      { name: 'filter', ty: 'OrderFilter', kind: 'builder', inside: ['state', 'customer', 'code', 'createdFrom'] },
      { name: 'page', ty: 'PageRequest', kind: 'page', inside: [] },
    ],
    shapes: [
      { text: '⦃r⦄.search(OrderFilter.builder().state(exact(OrderState.⦃n⦄)).build())', count: 18, files: ['demo://Shop/src/main/java/demo/shop/web/OrderController.java'], tests_only: false, declared: false, seen: [['DRAFT', 'CONFIRMED', 'DRAFT']], seen_in_tests: [['SHIPPED']], test_words: ['should', 'find', 'drafts'] },
      { text: '⦃r⦄.search(OrderFilter.builder().code(⦃n⦄).build())', count: 4, files: ['demo://Shop/src/test/java/demo/shop/service/OrderServiceTest.java'], tests_only: true, declared: false, seen: [], seen_in_tests: [['"A12"']], test_words: ['codice'] },
    ],
    words: ['search', 'orders', 'filter'], rules: ['per ordini usa OrderQueryService', 'per ordini non usare OrderArchiveService.search'],
    probes: [
      { command: 'cerca ordini in stato bozza', want: 'OrderService.search', got: 'OrderService.search', result: 'right' },
      { command: 'trova ordine con codice A12', want: 'OrderService.search', got: '', result: 'asked' },
      { command: 'cerca ordini del cliente', want: 'OrderService.search', got: '', result: 'silent' },
      { command: 'cerca ordini confermati', want: 'OrderService.search', got: 'OrderQueryService.findByState', result: 'wrong' },
    ],
    calls: 37, kept: 0.81,
  }),
  'bennu.bennu_command_prefer': { rule: 'per ordini usa OrderService', examples: 15, agreement: 11 },
  'bennu.bennu_command_words': COMMAND_WORDS,
  'bennu.bennu_command_word_save': null,
  'bennu.bennu_command_word_forget': null,
  'bennu.bennu_command_rules': { project: COMMAND_RULES_PROJECT, profile: COMMAND_RULES_PROFILE, lines: COMMAND_RULE_LINES },
  'bennu.bennu_command_rules_save': (p) => String(p.args?.text ?? '').split('\n').map((l) => l.trim()).filter(Boolean)
    .map((line) => COMMAND_RULE_LINES.find((r) => r.line === line) ?? { line, kind: 'unknown', read: '' }),
  'bennu.bennu_command_templates': COMMAND_TEMPLATES,
  'bennu.bennu_command_project_templates': COMMAND_PROJECT_TEMPLATES,
  'bennu.bennu_command_template_save': null,
  'bennu.bennu_command_template_forget': null,
  'bennu.bennu_command_unanswered': [
    { text: 'elimina messaggi vecchi di un mese', why: '«vecchi di un mese» names no field or value of Message' },
    { text: 'conta fatture scadute', why: 'no field of Invoice reads «scadute»' },
    { text: 'ordina clienti per', why: 'the sentence stops after «per»' },
  ],
  'bennu.bennu_command_run': (p) => String(p.args?.text ?? '').includes('conta')
    ? { words: [], outcome: { kind: 'code', template: 'customerService.count(CustomerFilter.builder().active(true).build())', asks: [], placement: 'here', member_at: 0, inject_at: 0, imports: [], import_at: 0, danger: false, understood: 'count Customer where active', why: [{ text: 'the project writes count with a filter', factor: 0.9 }], confidence: 0.71, learn_key: 'CustomerService.count' } }
    : { words: [], outcome: { kind: 'silent', why: 'No verb Bennu knows', hint: 'Start with what to do: cerca, conta, ordina…', chips: ['cerca', 'conta'], replace: '', into: '' } },
  // Must answer: the modal re-scans whenever `result` is null, so a null (or failing) reply makes it loop.
  'bennu.bennu_mojibake_project': {
    total_files_scanned: 214, files_with_hits: 2, total_hits: 3,
    files: [
      { file: `${BASE}/web/src/main/webapp/WEB-INF/messages_it.properties`, hits: [{ start: 120, end: 124, bad: 'Ã ', fix: 'à' }, { start: 310, end: 314, bad: 'Ã¨', fix: 'è' }] },
      { file: `${BASE}/core/src/main/java/it/comune/gestionale/core/model/Bando.java`, hits: [{ start: 842, end: 846, bad: 'Ã¹', fix: 'ù' }] },
    ],
  },
  'bennu.bennu_maven_model': {
    launcher: '/opt/maven/bin/mvn',
    modules: [
      { dir: '', artifact_id: 'gestionale-parent', name: 'Gestionale', packaging: 'pom', pom: `${BASE}/pom.xml`, plugins: [] },
      { dir: 'core', artifact_id: 'gestionale-core', name: '', packaging: 'jar', pom: `${BASE}/core/pom.xml`, plugins: [{ group_id: 'org.apache.maven.plugins', artifact_id: 'maven-compiler-plugin', version: '3.11.0', prefix: 'compiler', goals: ['compile', 'testCompile'], managed_only: false }] },
      { dir: 'web', artifact_id: 'gestionale-web', name: '', packaging: 'war', pom: `${BASE}/web/pom.xml`, plugins: [{ group_id: 'org.apache.maven.plugins', artifact_id: 'maven-war-plugin', version: '3.3.2', prefix: 'war', goals: ['war', 'exploded'], managed_only: false }] },
      { dir: 'batch', artifact_id: 'gestionale-batch', name: '', packaging: 'jar', pom: `${BASE}/batch/pom.xml`, plugins: [] },
    ],
    profiles: [{ id: 'dev', active_by_default: true, module: '' }, { id: 'prod', active_by_default: false, module: '' }],
    lifecycle: [
      { id: 'clean', hint: 'Delete target/', lifecycle: 'clean' }, { id: 'compile', hint: 'Compile the sources', lifecycle: 'default' },
      { id: 'test', hint: 'Run the unit tests', lifecycle: 'default' }, { id: 'package', hint: 'Build the jar / war', lifecycle: 'default' },
      { id: 'install', hint: 'Copy into ~/.m2', lifecycle: 'default' },
    ],
  },
  'bennu.bennu_todos': {
    truncated: false,
    items: [
      { file: `${BASE}/core/src/main/java/it/comune/gestionale/core/service/BandoServiceImpl.java`, line: 57, kind: 'TODO', text: 'validare la scadenza prima di chiudere il bando' },
      { file: `${BASE}/core/src/main/java/it/comune/gestionale/core/dao/BandoDaoImpl.java`, line: 34, kind: 'FIXME', text: 'la query ignora gli stati ARCHIVIATO' },
      { file: `${BASE}/web/src/main/java/it/comune/gestionale/web/action/BandoAction.java`, line: 120, kind: 'HACK', text: 'workaround per il token CSRF duplicato' },
    ],
  },
  'bennu.bennu_maven_status': {
    repository: '/Users/dev/.m2/repository', repository_exists: true, artifacts: 3812, versions: 9120, maven: '/opt/maven/bin/mvn',
    resolved_jars: 41, modules: ['gestionale-core', 'gestionale-web', 'gestionale-batch'],
    missing: [{ coord: 'it.comune:gestionale-legacy-lib:2.1.0', group_id: 'it.comune', artifact_id: 'gestionale-legacy-lib', version: '2.1.0', path: '/Users/dev/.m2/repository/it/comune/gestionale-legacy-lib/2.1.0', other_versions: ['2.0.3'], module: 'web', via: '' }],
    unversioned: [], shortfall: '1 dependency is not in the local repository',
  },
  'bennu.bennu_get_run_config': {
    active_id: 'rc1',
    configs: [
      { id: 'rc1', name: 'Gestionale web (Jetty)', kind: 'application', module: 'web', main_class: 'it.comune.gestionale.web.Launcher', program_args: '--port 8080', vm_args: '-Xmx512m -Dspring.profiles.active=dev', working_dir: '', env: [{ key: 'DB_URL', value: 'jdbc:oracle:thin:@db-test:1521/GEST' }], test_scope: 'class', test_target: '', debug_suspend: false },
      { id: 'rc2', name: 'Chiusura scaduti (batch)', kind: 'application', module: 'batch', main_class: 'it.comune.gestionale.batch.ChiusuraScaduti', program_args: '', vm_args: '', working_dir: '', env: [], test_scope: 'class', test_target: '' },
      { id: 'rc3', name: 'BandoServiceTest', kind: 'junit', module: 'core', main_class: '', program_args: '', vm_args: '', working_dir: '', env: [], test_scope: 'class', test_target: 'demo.app.service.BandoServiceTest' },
    ],
  },
  'bennu.bennu_get_naming_defaults': emptyNaming,
  'bennu.bennu_get_naming_config': javaNaming,
  'bennu.bennu_naming_catalog': {
    packs: [{ id: 'java', label: 'Java', extensions: ['java'], standard: javaRules, source: 'grammar', supported: ['type', 'method', 'field', 'constant', 'parameter', 'local', 'package'], present: true }],
    targets: ['type', 'method', 'field', 'constant', 'parameter', 'local', 'package'].map((id) => ({ id, label: id[0].toUpperCase() + id.slice(1), fileLocal: id === 'local' || id === 'parameter' })),
    conventions: ['any', 'camelCase', 'PascalCase', 'UPPER_SNAKE_CASE', 'snake_case'],
  },
  'bennu.bennu_get_tomcat_config': { tomcat_root: '', webapp_name: '' },
  'bennu.bennu_detect_tomcat': { valid: true, source_webapp: `${BASE}/web/src/main/webapp`, webapps: ['ROOT', 'gestionale', 'manager'], suggested: 'gestionale', jsp_count: 47 },
  'bennu.bennu_history_file': {
    path: `${BASE}/core/src/main/java/it/comune/gestionale/core/model/Bando.java`, deleted: false,
    revisions: [
      rev('r5', 120, 'saved', 3120),
      rev('r4', 3600, 'refactored', 3098, { title: 'Rename field scadenza', change: 'rn1' }),
      rev('r3', 86400, 'external', 2874, { title: 'Changed outside Arbor' }),
      rev('r2', 90000, 'saved', 2874, { label: 'Before JPA migration' }),
      rev('r1', 260000, 'created', 1210),
    ],
  },
  'bennu.bennu_history_deleted': [
    { path: `${BASE}/core/src/main/java/it/comune/gestionale/core/model/LegacyBando.java`, name: 'LegacyBando.java', at: (NOW - 7200) * 1000, kind: 'deleted', size: 2210, blob: 'd1', revisions: 6 },
  ],
  'bennu.get_bennu_workspaces': {
    active_id: 'w1',
    workspaces: [
      { id: 'w1', name: 'Gestionale', color_idx: 2, active_project: BASE, projects: [{ root: BASE, open_files: [], active_file: '' }, { root: '/Users/dev/projects/anagrafe', open_files: [], active_file: '' }] },
      { id: 'w2', name: 'Strumenti', color_idx: 7, active_project: '/Users/dev/projects/rust-service', projects: [{ root: '/Users/dev/projects/rust-service', open_files: [], active_file: '' }] },
    ],
  },
  'bennu.bennu_module_graph': {
    ecosystem: 'maven',
    nodes: [
      node('gestionale-core', 'jar', 0, 2, 0, 14, 0, 2),
      node('gestionale-web', 'war', 1, 0, 1, 22, 1, 0),
      node('gestionale-batch', 'jar', 1, 0, 1, 6, 1, 0),
    ],
    edges: [edge(1, 0), edge(2, 0)],
    cycles: [], depth: 2, external_total: 38, truncated: false,
  },
  'bennu.bennu_project_modules': [{ kind: 'Maven', dir: '.' }, { kind: 'Maven', dir: 'core' }, { kind: 'Maven', dir: 'web' }, { kind: 'Maven', dir: 'batch' }],
  'bennu.bennu_jpa_form_model': {
    entities: [
      entity('Bando', 'BANDI', [['id', 'Long'], ['titolo', 'String'], ['scadenza', 'Date'], ['stato', 'StatoBando'], ['importo', 'BigDecimal']]),
      entity('Allegato', 'ALLEGATI', [['id', 'Long'], ['nome', 'String'], ['bando.titolo', 'String']], false),
    ],
    repositories: [{ fqcn: 'it.comune.gestionale.core.dao.BandoRepository', simple: 'BandoRepository', entity: 'Bando', file: `${BASE}/core/src/main/java/it/comune/gestionale/core/dao/BandoRepository.java` }],
    subjects: [['find', 'Return the matching rows'], ['count', 'Count the matching rows'], ['exists', 'Whether any row matches'], ['delete', 'Remove the matching rows']],
    keywords: [
      { keyword: '', label: 'equals', args: 1, collection: false }, { keyword: 'Not', label: 'not equal to', args: 1, collection: false },
      { keyword: 'Like', label: 'like', args: 1, collection: false }, { keyword: 'Between', label: 'between', args: 2, collection: false },
      { keyword: 'In', label: 'in', args: 1, collection: true }, { keyword: 'IsNull', label: 'is null', args: 0, collection: false },
    ],
    lifecycle: [['PrePersist', 'Before the row is first saved'], ['PostLoad', 'After the row is read'], ['PreUpdate', 'Before an update is flushed']],
    relations: ['OneToMany', 'ManyToOne', 'ManyToMany', 'OneToOne'],
  },
  'bennu.bennu_class_index': CLASS_INDEX,
  'bennu.bennu_index_stats': { types: 214, members: 1873, jdk_version: '1.8', jar_count: 42, actions: 18, beans: 31, relations: 96, type_names: 28450, ready: true, engine: 'bennu-index', provider_stage: 'dependencies' },
  'bennu.bennu_index_entries': (p) => {
    const kind = String((p.args as { kind?: string })?.kind);
    const byKind: Record<string, unknown[]> = {
      members: [
        { primary: 'chiudiBando', secondary: 'demo.app.service.BandoService · void chiudiBando(Long)', file: CLASS_INDEX[3].file, line: 18, kind: 'method' },
        { primary: 'findByStato', secondary: 'it.comune.gestionale.core.dao.BandoDao · List<Bando> findByStato(StatoBando)', file: CLASS_INDEX[5].file, line: 22, kind: 'method' },
        { primary: 'scadenza', secondary: 'it.comune.gestionale.core.model.Bando · Date scadenza', file: CLASS_INDEX[0].file, line: 31, kind: 'field' },
      ],
      jars: [
        { primary: 'struts2-core-2.5.30.jar', secondary: '/Users/dev/.m2/repository/org/apache/struts/struts2-core/2.5.30/struts2-core-2.5.30.jar', file: null, line: null, kind: 'jar' },
        { primary: 'spring-context-5.3.27.jar', secondary: '/Users/dev/.m2/repository/org/springframework/spring-context/5.3.27/spring-context-5.3.27.jar', file: null, line: null, kind: 'jar' },
        { primary: 'hibernate-core-5.6.15.Final.jar', secondary: '/Users/dev/.m2/repository/org/hibernate/hibernate-core/5.6.15.Final/hibernate-core-5.6.15.Final.jar', file: null, line: null, kind: 'jar' },
      ],
      jdk: [{ primary: 'Language level', secondary: '1.8 · maven.compiler.source', file: null, line: null, kind: 'module' }],
      beans: [
        { primary: 'bandoService', secondary: CLASS_INDEX[4].fqcn, file: `${BASE}/core/src/main/resources/applicationContext.xml`, line: 14, kind: 'bean' },
        { primary: 'bandoDao', secondary: CLASS_INDEX[6].fqcn, file: `${BASE}/core/src/main/resources/applicationContext.xml`, line: 22, kind: 'bean' },
      ],
      actions: [{ primary: '/bando/list', secondary: CLASS_INDEX[7].fqcn, file: `${BASE}/web/src/main/resources/struts.xml`, line: 9, kind: 'action' }],
      relations: [{ primary: 'bandoService → bandoDao', secondary: 'bean-ref', file: null, line: null, kind: 'relation' }],
    };
    return byKind[kind] ?? [];
  },
  'bennu.bennu_validation_context': {
    action_simple: 'BandoAction',
    action_fqcn: 'it.comune.gestionale.web.action.BandoAction',
    properties: ['titolo', 'descrizione', 'scadenza', 'importo', 'email'],
    existing_fields: ['titolo'],
  },
  'bennu.bennu_validator_catalog': [
    vp('requiredstring', 'Required string', [['trim', 'bool', false]]),
    vp('required', 'Required'),
    vp('stringlength', 'String length', [['minLength', 'int', false], ['maxLength', 'int', false], ['trim', 'bool', false]]),
    vp('int', 'Integer range', [['min', 'int', false], ['max', 'int', false]]),
    vp('double', 'Decimal range', [['minInclusive', 'double', false], ['maxInclusive', 'double', false]]),
    vp('date', 'Date range', [['min', 'date', false], ['max', 'date', false]]),
    vp('email', 'E-mail address'),
    vp('regex', 'Regular expression', [['regex', 'regex', true], ['caseSensitive', 'bool', false]]),
    vp('fieldexpression', 'Field expression', [['expression', 'ognl', true]]),
    vp('expression', 'Expression', [['expression', 'ognl', true]], false),
  ],
  'bennu.bennu_format_settings': {
    defaults: DEFAULT_FORMAT_STYLE,
    global: FORMAT_GLOBAL,
    project: FORMAT_PROJECT,
    effective: effectiveStyle({ defaults: DEFAULT_FORMAT_STYLE, global: FORMAT_GLOBAL, detected: FORMAT_DETECTED, editorconfig: FORMAT_EDITORCONFIG, project: FORMAT_PROJECT }),
    editorconfig: FORMAT_EDITORCONFIG,
    detected: FORMAT_DETECTED,
  },
  'bennu.bennu_format_set_global': null,
  'bennu.bennu_format_set_project': null,
  'bennu.bennu_format_preview': (p) => fakeFormat(String(p.args?.source ?? ''), p.args?.style ?? {}),
  'bennu.bennu_format_detect': {
    files: 214,
    patch: { indent_width: 4, brace_method: 'next_line', brace_block: 'next_line', line_width: 140, wrap_chain: 'chop' },
    evidence: [
      { key: 'indent_width', value: 4, share: 0.97, samples: 6120 },
      { key: 'brace_method', value: 'next_line', share: 0.91, samples: 1380 },
      { key: 'brace_block', value: 'next_line', share: 0.88, samples: 3410 },
      { key: 'line_width', value: 140, share: 0.95, samples: 214 },
      { key: 'wrap_chain', value: 'chop', share: 0.82, samples: 96 },
    ],
  },
  'bennu.bennu_validation_author': (p) => String((p.args as { existing_xml?: string })?.existing_xml ?? ''),
};
