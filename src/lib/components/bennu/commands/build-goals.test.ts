import { describe, expect, it } from 'vitest';
import { resolveBuildPlace, sameName, type BuildWorld } from './build-goals';

const world: BuildWorld = {
  active: { root: 'C:/w/ordini', kind: 'maven' },
  projects: [
    { root: 'C:/w/ordini', name: 'ordini' },
    { root: 'C:/w/geneweb-repo', name: 'geneweb' },
    { root: 'C:/w/billing', name: 'billing' },
  ],
  modules: [
    { root: 'C:/w/ordini', dir: '.', kind: 'Maven' },
    { root: 'C:/w/ordini', dir: 'core', kind: 'Maven' },
    { root: 'C:/w/ordini', dir: 'services/api', kind: 'Maven' },
    { root: 'C:/w/billing', dir: '.', kind: 'Gradle' },
  ],
};

describe('a build said in words', () => {
  it('runs on the open project when no place is said', () => {
    expect(resolveBuildPlace({ goals: ['clean', 'install'] }, world)).toEqual({ root: 'C:/w/ordini', module: '', tool: 'maven', label: 'ordini' });
  });

  it('finds a project of the workspace by its name or its folder', () => {
    expect(resolveBuildPlace({ goals: ['clean', 'install'], target: 'geneweb-repo' }, world)?.root).toBe('C:/w/geneweb-repo');
    expect(resolveBuildPlace({ goals: ['clean', 'install'], target: 'Geneweb' }, world)?.root).toBe('C:/w/geneweb-repo');
    expect(resolveBuildPlace({ goals: ['clean', 'build'], target: 'billing' }, world)?.tool).toBe('gradle');
  });

  it('finds a module of the open project', () => {
    expect(resolveBuildPlace({ goals: ['test'], target: 'core' }, world)).toEqual({ root: 'C:/w/ordini', module: 'core', tool: 'maven', label: 'core' });
    expect(resolveBuildPlace({ goals: ['package'], target: 'api' }, world)?.module).toBe('services/api');
  });

  it('says nothing is called so rather than guessing', () => {
    expect(resolveBuildPlace({ goals: ['install'], target: 'magazzino' }, world)).toBeNull();
  });

  it('compares names as they are typed', () => {
    expect(sameName('geneweb-repo', 'GenewebRepo')).toBe(true);
    expect(sameName('geneweb-repo', 'geneweb')).toBe(true);
    expect(sameName('core', 'score')).toBe(false);
  });
});
