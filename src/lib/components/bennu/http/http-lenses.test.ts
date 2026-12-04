import { describe, expect, it } from 'vitest';
import { httpLenses } from './http-lenses';

const FILE = `@host = http://x
@token = abc

### Login
# @name login
POST {{host}}/login

### List
GET {{host}}/orders
Authorization: Bearer {{login.response.body.token}}
X-Other: {{ token }}
`;

describe('httpLenses', () => {
  const lenses = httpLenses(FILE, '/p/a.http', (t) => (t === 'Login' ? '200 · 61 ms' : null));
  const titles = lenses.map((l) => l.title);

  it('counts the usages of a variable and of a named request', () => {
    expect(titles).toContain('2 usages'); // host
    expect(lenses.filter((l) => l.title === '1 usage')).toHaveLength(2); // token and login
  });

  it('puts a Run row over every request, on its separator', () => {
    const runs = lenses.filter((l) => l.title === '▶ Run');
    expect(runs).toHaveLength(2);
    expect(runs[0].press).toEqual({ kind: 'run', line: 6 });
  });

  it('says what the last run answered, only for a request that was run', () => {
    expect(titles.filter((t) => t === '200 · 61 ms')).toHaveLength(1);
  });

  it('reports the exact byte span of each use', () => {
    const host = lenses.find((l) => l.title === '2 usages');
    const hit = host?.press && host.press.kind === 'usages' ? host.press.hits[0] : null;
    expect(FILE.slice(hit!.start, hit!.end)).toBe('host');
  });
});
