import { describe, expect, it } from 'vitest';
import type { DetectedEndpoint } from '$lib/types/hirundo';
import { matchEndpoint, resolveVariables, toCurl } from './http-curl';
import { parseHttpBlocks } from './http-structure';

const FILE = `@host = http://localhost:8080

### Create
POST {{host}}/api/orders
  ?dry=true
Content-Type: application/json

{ "a": "it's" }
`;

const endpoint = (methods: string[], path: string): DetectedEndpoint =>
  ({ id: path, methods, path, controller: 'C', handler: 'h', return_type: '', produces: '', params: [], file: '/C.java', line: 3 }) as DetectedEndpoint;

describe('toCurl', () => {
  it('fills the file variables, joins the query and quotes the body', () => {
    const [block] = parseHttpBlocks(FILE);
    expect(toCurl(FILE, block)).toBe(
      `curl -X POST 'http://localhost:8080/api/orders?dry=true' -H 'Content-Type: application/json' --data '{ "a": "it'\\''s" }'`,
    );
  });

  it('leaves a variable it does not know', () => {
    const text = 'GET {{base}}/x\n';
    expect(toCurl(text, parseHttpBlocks(text)[0])).toBe(`curl -X GET '{{base}}/x'`);
  });
});

describe('resolveVariables', () => {
  it('goes through variables that use variables', () => {
    const vars = new Map([['host', 'http://h'], ['api', '{{host}}/v1']]);
    expect(resolveVariables('{{api}}/orders', vars)).toEqual({ text: 'http://h/v1/orders', complete: true });
  });

  it('says what is left over', () => {
    expect(resolveVariables('{{base}}/x', new Map())).toEqual({ text: '{{base}}/x', complete: false });
  });
});

describe('matchEndpoint', () => {
  const all = [endpoint(['GET'], '/api/orders/{id}'), endpoint(['POST'], '/api/orders')];

  it('matches by method and path, a variable standing for one segment', () => {
    expect(matchEndpoint('GET', '{{host}}/api/orders/{{orderId}}?x=1', all)?.path).toBe('/api/orders/{id}');
    expect(matchEndpoint('POST', 'http://h:1/api/orders', all)?.path).toBe('/api/orders');
  });

  it('does not match another method or another depth', () => {
    expect(matchEndpoint('DELETE', '{{host}}/api/orders', all)).toBeNull();
    expect(matchEndpoint('GET', '{{host}}/api/orders/1/items', all)).toBeNull();
  });
});
