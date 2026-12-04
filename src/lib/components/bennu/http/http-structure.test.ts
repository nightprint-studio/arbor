import { describe, expect, it } from 'vitest';
import { parseHttpBlocks, urlSpans, urlStart } from './http-structure';

const FILE = `# Orders API
@host = http://localhost:8080
@orderId = 42

### Login
POST {{host}}/auth/login
Content-Type: application/json
Accept: application/json

{
  "user": "a"
}

### List
GET {{host}}/api/orders
  ?status=open
  &page=1
Authorization: Bearer x

###
DELETE {{host}}/api/orders/{{orderId}}
`;

describe('parseHttpBlocks', () => {
  const blocks = parseHttpBlocks(FILE);

  it('finds one block per request, ignoring the preamble', () => {
    expect(blocks.map((b) => [b.method, b.request])).toEqual([['POST', 6], ['GET', 15], ['DELETE', 21]]);
  });

  it('reads the title after the separator', () => {
    expect(blocks[0].title).toBe('Login');
    expect(blocks[2].title).toBe('');
    expect(blocks[0].separator).toBe(5);
  });

  it('splits headers from body', () => {
    expect(blocks[0].headers).toEqual({ from: 7, to: 8 });
    expect(blocks[0].body).toEqual({ from: 10, to: 12 });
    expect(blocks[0].last).toBe(12);
  });

  it('keeps query continuation lines out of the headers', () => {
    expect(blocks[1].continuation).toEqual([16, 17]);
    expect(blocks[1].headers).toEqual({ from: 18, to: 18 });
    expect(blocks[1].body).toBeNull();
  });

  it('a request with nothing after it has neither headers nor body', () => {
    expect(blocks[2].headers).toBeNull();
    expect(blocks[2].last).toBe(21);
  });

  it('a file starting without a separator still has its first request', () => {
    const [b] = parseHttpBlocks('GET http://x/y\n');
    expect(b.separator).toBeNull();
    expect(b.first).toBe(1);
  });
});

describe('urlSpans', () => {
  const kinds = (line: string) => urlSpans(line, urlStart(line)).map((s) => `${s.kind}:${line.slice(s.from, s.to)}`);

  it('breaks a full URL into scheme, host, path segments and query', () => {
    expect(kinds('GET https://api.acme.io/v1/orders?status=open&page=2')).toEqual([
      'scheme:https://',
      'host:api.acme.io',
      'sep:/',
      'segment:v1',
      'sep:/',
      'segment:orders',
      'query-mark:?',
      'query-key:status',
      'query-mark:=',
      'query-value:open',
      'query-mark:&',
      'query-key:page',
      'query-mark:=',
      'query-value:2',
    ]);
  });

  it('marks variables, path ones included, wherever they are', () => {
    expect(kinds('DELETE {{host}}/orders/{id}/items/{{item}}')).toEqual([
      'var:{{host}}',
      'sep:/',
      'segment:orders',
      'sep:/',
      'var:{id}',
      'sep:/',
      'segment:items',
      'sep:/',
      'var:{{item}}',
    ]);
  });

  it('stops at the HTTP version', () => {
    expect(kinds('GET /a HTTP/1.1')).toEqual(['sep:/', 'segment:a']);
  });

  it('reads a continuation line as query', () => {
    const line = '  &page=1';
    expect(urlSpans(line, 2, true).map((s) => `${s.kind}:${line.slice(s.from, s.to)}`)).toEqual([
      'query-mark:&',
      'query-key:page',
      'query-mark:=',
      'query-value:1',
    ]);
  });
});
