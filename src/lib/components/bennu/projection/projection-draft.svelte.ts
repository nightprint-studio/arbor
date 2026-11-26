/**
 * The Projection modal's draft: what it reads from the project, what the user has chosen, and the
 * plan the backend makes from both.
 *
 * One factory, one instance per open modal. The panes are given this object and render it; none of
 * them holds a choice of its own, which is what lets "where the columns come from", "what it looks
 * like" and "what gets written" stay three readings of one state.
 *
 * Everything that costs a round trip is debounced and abandoned when superseded: a query being typed
 * asks the backend to read it, and an answer for text that has already changed is dropped.
 */
import {
  jpaFormModel, jpaProjectionAnalyse, jpaProjectionAudit, jpaProjectionDtos, jpaProjectionPlan, jpaProjectionSources,
  type JpaDtoCandidate,
  type JpaAuditView, type JpaFormModel, type JpaLombok, type JpaProjectionPlan, type JpaProjectionShape,
  type JpaProjectionSources, type JpaQueryAnalysis, type JpaQuerySource,
} from '$lib/ipc/bennu/jpa';
import { projectStore } from '$lib/stores/bennu/project.svelte';
import { createFileFromTemplate } from '$lib/ipc/bennu/templates';
import { didChange } from '$lib/ipc/bennu/nav';
import { javaKindStore } from '$lib/stores/bennu/java-kinds.svelte';
import { toastStore } from '$lib/feedback/stores/toasts.svelte';
import { applyByteEdits } from '$lib/components/bennu/rename-apply';
import { defaultName, entityRows, queryRows, toSpec, type ModalChoices, type PropRow, type ProjectionSource, type RowEdit } from './projection-model';

const DEBOUNCE_MS = 200;

/** `startIn` opens it on a given source (the Command Palette's *Check projections* asks for `audit`). */
export function createProjectionDraft(fromFile: string | null, startIn: ProjectionSource | null = null) {
  const root = $derived(projectStore.project?.root ?? '');

  // ── What the project says ──────────────────────────────────────────────────
  let form = $state<JpaFormModel | null>(null);
  let sources = $state<JpaProjectionSources | null>(null);
  let loadError = $state('');

  // ── What the user chose ────────────────────────────────────────────────────
  let source = $state<ProjectionSource>('entity');
  let entityFqcn = $state('');
  let selected = $state<Set<string>>(new Set());
  let filter = $state('');
  let queryText = $state('');
  let pickedIndex = $state<number | null>(null);
  let shape = $state<JpaProjectionShape>('interface');
  let lombok = $state<JpaLombok>('none');
  let name = $state('');
  let nameTouched = false;
  let pkg = $state('');
  let nested = $state(false);
  let dto = $state(false);
  // An existing DTO the interface is linked to, and the candidates — read when the picker is first shown.
  let linkDto = $state('');
  let dtos = $state<JpaDtoCandidate[]>([]);
  let dtosLoaded = false;
  let rewrite = $state(true);
  let extendsList = $state<string[]>([]);
  let edits = $state<Record<string, RowEdit>>({});

  // ── What was derived from it ───────────────────────────────────────────────
  let analysis = $state<JpaQueryAnalysis | null>(null);
  let analyseError = $state('');
  let analysing = $state(false);
  let plan = $state<JpaProjectionPlan | null>(null);
  let planError = $state('');
  let audits = $state<JpaAuditView[] | null>(null);
  let auditError = $state('');
  let auditSource = '';
  let auditPick = $state('');
  let busy = $state(false);

  const entity = $derived(form?.entities.find((e) => e.fqcn === entityFqcn) ?? null);
  const picked = $derived<JpaQuerySource | null>(pickedIndex !== null ? (sources?.queries[pickedIndex] ?? null) : null);
  /** The picked query, while its text is still the one in the repository: only then is it THAT query. */
  const pickedUnedited = $derived(picked && picked.text === queryText ? picked : null);
  const repositoryFqcn = $derived.by(() => {
    if (sources?.repository) return sources.repository;
    const own = form?.repositories.filter((r) => entity && r.entity.endsWith(entity.simple)) ?? [];
    return own[0]?.fqcn ?? '';
  });
  const repository = $derived(form?.repositories.find((r) => r.fqcn === repositoryFqcn) ?? null);

  const rows = $derived.by((): PropRow[] => {
    if (source === 'query') return analysis ? queryRows(analysis, edits) : [];
    return entity ? entityRows(entity.properties, selected, edits) : [];
  });

  const choices = $derived<ModalChoices>({
    source, shape, lombok, name, pkg, nested, dto, linkDto, rewrite, extendsList, rows,
    query: source === 'query' && analysis
      ? {
          text: queryText,
          native: analysis.native,
          repository: pickedUnedited?.repository ?? '',
          method: pickedUnedited?.method ?? '',
        }
      : null,
  });

  // ── Loading ────────────────────────────────────────────────────────────────
  $effect(() => {
    if (!root) return;
    let cancelled = false;
    void Promise.all([jpaFormModel(root), jpaProjectionSources(root, fromFile)])
      .then(([f, s]) => {
        if (cancelled) return;
        form = f;
        sources = s;
        entityFqcn = s.entity || f.entities.find((e) => e.kind === 'entity')?.fqcn || f.entities[0]?.fqcn || '';
        pkg = s.packages[0] ?? '';
        // Asked for by name (and a repository to check); else a repository's own queries are the point;
        // otherwise the entity's fields.
        source =
          startIn === 'audit' && s.repository ? 'audit'
          : s.repository && s.queries.some((q) => q.scope === 'repository') ? 'query'
          : 'entity';
        retitle();
      })
      .catch((e) => { if (!cancelled) loadError = String(e); });
    return () => { cancelled = true; };
  });

  function retitle() {
    if (nameTouched) return;
    name = defaultName(source, entity?.simple ?? '', picked);
  }

  // A query is read as it is typed; an answer for text that has since changed is dropped.
  $effect(() => {
    const text = queryText;
    const hint = pickedUnedited?.native;
    if (source !== 'query' || !root) return;
    if (!text.trim()) { analysis = null; analyseError = ''; return; }
    let cancelled = false;
    analysing = true;
    const t = setTimeout(() => {
      void jpaProjectionAnalyse(root, text, hint)
        .then((a) => { if (!cancelled) { analysis = a; analyseError = ''; if (a.entity && form) entityFor(a.entity); } })
        .catch((e) => { if (!cancelled) { analysis = null; analyseError = String(e); } })
        .finally(() => { if (!cancelled) analysing = false; });
    }, DEBOUNCE_MS);
    return () => { cancelled = true; clearTimeout(t); analysing = false; };
  });

  /** The entity a query reads decides the package and the types, unless the user already moved off it. */
  function entityFor(simple: string) {
    const e = form?.entities.find((x) => x.simple === simple);
    if (e && e.fqcn !== entityFqcn && !picked) entityFqcn = e.fqcn;
  }

  // What would be written for the choices so far.
  $effect(() => {
    if (source === 'audit' || !root || !entityFqcn) { plan = null; return; }
    const spec = toSpec(choices);
    const file = repository?.file;
    const open: [string, string] | undefined = file && projectStore.sourceOf(file) ? [file, projectStore.sourceOf(file)] : undefined;
    let cancelled = false;
    const t = setTimeout(() => {
      void jpaProjectionPlan({ root, entity: entityFqcn, repository: repositoryFqcn || undefined, open, spec })
        .then((p) => { if (!cancelled) { plan = p; planError = ''; } })
        .catch((e) => { if (!cancelled) { plan = null; planError = String(e); } });
    }, 120);
    return () => { cancelled = true; clearTimeout(t); };
  });

  // The comparison of the opened repository, for "Check existing".
  $effect(() => {
    const file = repository?.file;
    if (source !== 'audit' || !root || !file) return;
    const text = projectStore.sourceOf(file) ?? '';
    auditSource = text;
    let cancelled = false;
    void jpaProjectionAudit(root, file, text)
      .then((a) => { if (!cancelled) { audits = a; auditError = ''; if (!a.some((x) => x.method === auditPick)) auditPick = a[0]?.method ?? ''; } })
      .catch((e) => { if (!cancelled) auditError = String(e); });
    return () => { cancelled = true; };
  });

  // ── Applying ───────────────────────────────────────────────────────────────
  const fixes = $derived((audits ?? []).flatMap((a) => a.rows.flatMap((r) => (r.fix ? [r.fix] : []))));

  async function applyFixes(): Promise<boolean> {
    const file = repository?.file;
    if (!file || !fixes.length) return false;
    if ((projectStore.sourceOf(file) ?? '') !== auditSource) {
      toastStore.show('The file changed since the check — it has been run again.', 'warning');
      audits = await jpaProjectionAudit(root, file, projectStore.sourceOf(file) ?? '');
      auditSource = projectStore.sourceOf(file) ?? '';
      return false;
    }
    await projectStore.saveText(file, applyByteEdits(auditSource, fixes.flatMap((f) => f.edits)));
    await projectStore.openFile(file);
    toastStore.show(`${fixes.length} fix${fixes.length === 1 ? '' : 'es'} applied`, 'success');
    return true;
  }

  /** Write the plan: files first, then the repository in one edit (the nested type and the re-spelled aliases). */
  async function applyPlan(p: JpaProjectionPlan): Promise<boolean> {
    // A new file goes through the verb that **creates** it — its folders included, an existing file
    // refused — and not through the editor's save, which writes into a folder that must already be
    // there and, when it is not, fails without telling anybody. The failure used to end with the
    // file's tab open on a path that did not exist.
    for (const f of p.files) {
      await createFileFromTemplate(root, f.path, f.content);
      // And the index: it learns of a file from a save or from this, and `createFileFromTemplate` is not
      // a save. Only the one the editor then opens used to be read — the rest (a companion interface, a
      // second DTO) were on disk and in no index, which is how a type "disappears" from a project.
      void didChange(f.path, f.content).catch(() => { /* no BE / unowned file — the next reindex finds it */ });
      if (f.path.toLowerCase().endsWith('.java')) javaKindStore.observe(f.path, f.content);
    }
    const byFile = new Map<string, { start: number; end: number; new_text: string }[]>();
    const add = (file: string, e: { start: number; end: number; new_text: string }) => byFile.set(file, [...(byFile.get(file) ?? []), e]);
    if (p.insertion) add(p.insertion.file, { start: p.insertion.offset, end: p.insertion.offset, new_text: p.insertion.text });
    for (const e of p.edits) add(e.file, { start: e.start, end: e.end, new_text: e.new_text });
    for (const [file, list] of byFile) {
      await projectStore.openFile(file);
      await projectStore.saveText(file, applyByteEdits(projectStore.sourceOf(file), list));
    }
    projectStore.refreshTree();
    const first = p.files[0]?.path ?? p.insertion?.file;
    if (first) await projectStore.openFile(first);
    toastStore.show(p.files.length ? `Created ${p.files.map((f) => f.path.split('/').pop()).join(', ')}` : 'Added', 'success');
    return true;
  }

  async function apply(): Promise<boolean> {
    if (busy) return false;
    busy = true;
    try {
      if (source === 'audit') return await applyFixes();
      if (!plan || plan.blocked) return false;
      return await applyPlan(plan);
    } catch (e) {
      // Say why: the path and the reason are the backend's, and "could not write" alone is a shrug.
      const why = e instanceof Error ? e.message : String(e);
      toastStore.show(`Could not write the projection — ${why}`, 'error');
      return false;
    } finally {
      busy = false;
    }
  }

  return {
    get root() { return root; },
    get loading() { return !form && !loadError; },
    get loadError() { return loadError; },
    get form() { return form; },
    get sources() { return sources; },
    get entity() { return entity; },
    get repository() { return repository; },
    get repositoryFile() { return repository?.file ?? ''; },
    get hasRepository() { return !!repository; },
    get opensOnRepository() { return !!sources?.repository; },

    get source() { return source; },
    setSource(s: ProjectionSource) { source = s; retitle(); },
    get entityFqcn() { return entityFqcn; },
    setEntity(f: string) { entityFqcn = f; selected = new Set(); edits = {}; retitle(); },
    get selected() { return selected; },
    toggleProperty(path: string, on: boolean) {
      const next = new Set(selected);
      if (on) next.add(path); else next.delete(path);
      selected = next;
    },
    get filter() { return filter; },
    setFilter(v: string) { filter = v; },

    /** Bindable: the query box edits it directly. */
    get queryText() { return queryText; },
    set queryText(v: string) { queryText = v; },
    get pickedIndex() { return pickedIndex; },
    get picked() { return picked; },
    pickQuery(i: number) {
      pickedIndex = i;
      const q = sources?.queries[i];
      if (!q) return;
      queryText = q.text;
      edits = {};
      retitle();
    },
    get analysis() { return analysis; },
    get analyseError() { return analyseError; },
    get analysing() { return analysing; },

    get shape() { return shape; },
    setShape(s: JpaProjectionShape) { shape = s; if (s !== 'interface') { dto = false; linkDto = ''; } },
    get lombok() { return lombok; },
    setLombok(l: JpaLombok) { lombok = l; },
    get name() { return name; },
    setName(v: string) { name = v; nameTouched = true; },
    get pkg() { return pkg; },
    setPkg(v: string) { pkg = v; },
    get nested() { return nested; },
    setNested(v: boolean) { nested = v; },
    get dto() { return dto; },
    setDto(v: boolean) { dto = v; if (v) linkDto = ''; },
    get linkDto() { return linkDto; },
    setLinkDto(v: string) { linkDto = v; if (v) dto = false; },
    get dtos() { return dtos; },
    /** The project's classes and records, read the first time the picker needs them. */
    loadDtos() {
      if (dtosLoaded || !root) return;
      dtosLoaded = true;
      void jpaProjectionDtos(root).then((d) => { dtos = d; }).catch(() => { dtosLoaded = false; });
    },
    get sourceRoot() { return sources?.source_root ?? ''; },
    get rewrite() { return rewrite; },
    setRewrite(v: boolean) { rewrite = v; },
    get extendsList() { return extendsList; },
    toggleExtends(simple: string, on: boolean) {
      extendsList = on ? [...extendsList, simple] : extendsList.filter((x) => x !== simple);
    },
    get rows() { return rows; },
    editRow(key: string, patch: RowEdit) { edits = { ...edits, [key]: { ...edits[key], ...patch } }; },

    get plan() { return plan; },
    get planError() { return planError; },
    get audits() { return audits; },
    get auditError() { return auditError; },
    get auditPick() { return auditPick; },
    setAuditPick(m: string) { auditPick = m; },
    get auditSourceText() { return auditSource; },
    get fixes() { return fixes; },
    get busy() { return busy; },
    /** Whether the primary button can be pressed. */
    get canApply() {
      if (busy) return false;
      return source === 'audit' ? fixes.length > 0 : !!plan && !plan.blocked && rows.some((r) => r.include);
    },
    apply,
  };
}

export type ProjectionDraft = ReturnType<typeof createProjectionDraft>;
