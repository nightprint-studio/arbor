import { describe, expect, it } from 'vitest';
import type { WsdlOperation } from '$lib/ipc/bennu/soap';
import { endpointOf, filterOperations, operationDetail, operationToKeep, stepOperation } from './operations';

const op = (name: string, extra: Partial<WsdlOperation> = {}): WsdlOperation => ({
  name,
  action: `urn:${name}`,
  modelled: true,
  input: name,
  output: `${name}Response`,
  ...extra,
});

const ops = [op('GetWeather'), op('GetForecast'), op('Ping', { modelled: false, input: null, output: null })];

describe('filterOperations', () => {
  it('keeps the WSDL order and everything for an empty query', () => {
    expect(filterOperations(ops, '  ').map((o) => o.name)).toEqual(['GetWeather', 'GetForecast', 'Ping']);
  });

  it('matches every word, in the name, the action or the elements', () => {
    expect(filterOperations(ops, 'get forecast').map((o) => o.name)).toEqual(['GetForecast']);
    expect(filterOperations(ops, 'urn:ping').map((o) => o.name)).toEqual(['Ping']);
    expect(filterOperations(ops, 'weatherresponse').map((o) => o.name)).toEqual(['GetWeather']);
    expect(filterOperations(ops, 'nothing')).toEqual([]);
  });
});

describe('operationDetail', () => {
  it('says what goes in and what comes out, or why it cannot be picked', () => {
    expect(operationDetail(ops[0])).toBe('GetWeather → GetWeatherResponse');
    expect(operationDetail(op('OneWay', { output: null }))).toBe('OneWay');
    expect(operationDetail(ops[2])).toContain('paste an envelope');
  });
});

describe('operationToKeep', () => {
  it('keeps a valid choice, else takes the first pickable one, else nothing', () => {
    expect(operationToKeep(ops, 'GetForecast')).toBe('GetForecast');
    expect(operationToKeep(ops, 'Gone')).toBe('GetWeather');
    expect(operationToKeep(ops, 'Ping')).toBe('GetWeather');
    expect(operationToKeep([ops[2]], '')).toBe('');
  });
});

describe('stepOperation', () => {
  it('moves through the pickable ones and stops at the ends', () => {
    expect(stepOperation(ops, 'GetWeather', 1)).toBe('GetForecast');
    expect(stepOperation(ops, 'GetForecast', 1)).toBe('GetForecast');
    expect(stepOperation(ops, 'GetWeather', -1)).toBe('GetWeather');
  });

  it('starts from the matching end when nothing is picked', () => {
    expect(stepOperation(ops, '', 1)).toBe('GetWeather');
    expect(stepOperation(ops, '', -1)).toBe('GetForecast');
    expect(stepOperation([ops[2]], 'x', 1)).toBe('x');
  });
});

describe('endpointOf', () => {
  it('drops ?wsdl, in any case, and nothing else', () => {
    expect(endpointOf('http://h:8080/ws/svc?wsdl')).toBe('http://h:8080/ws/svc');
    expect(endpointOf('http://h/ws/svc?WSDL')).toBe('http://h/ws/svc');
    expect(endpointOf('http://h/ws/svc.wsdl')).toBe('http://h/ws/svc.wsdl');
  });
});
