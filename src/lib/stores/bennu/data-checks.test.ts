import { describe, expect, it } from 'vitest';
import { camel, className, countSql, distinctSql, missingFromEnum, sampleSnippet } from './data-checks';

describe('the data requests of the short command', () => {
  it('counts any read', () => {
    expect(countSql('SELECT * FROM ordini WHERE d = current_date;')).toBe('SELECT COUNT(*) AS n FROM (SELECT * FROM ordini WHERE d = current_date) q');
    expect(distinctSql('ORDINI', 'STATO')).toBe('SELECT STATO AS value, COUNT(*) AS n FROM ORDINI GROUP BY STATO ORDER BY STATO');
  });

  it('keeps the values an enum does not have', () => {
    const rows = [['BOZZA', 4], ['ANNULLATO', 2], [null, 1]];
    expect(missingFromEnum(rows, ['BOZZA', 'INVIATO'], false)).toEqual([{ value: 'ANNULLATO', rows: 2 }]);
    expect(missingFromEnum([[0, 3], [5, 1], ['1', 2]], ['A', 'B'], true)).toEqual([{ value: '5', rows: 1 }]);
  });

  it('writes a real row as a builder or as JSON', () => {
    expect(camel('DATA_CONSEGNA')).toBe('dataConsegna');
    expect(className('order_line')).toBe('OrderLine');
    expect(sampleSnippet(['ID', 'STATO'], [7, 'BOZZA'], 'ordine', true)).toBe('Ordine.builder()\n        .id(7)\n        .stato("BOZZA")\n        .build()');
    expect(JSON.parse(sampleSnippet(['ID', 'NOTE'], [7, null], 'ordine', false))).toEqual({ id: 7, note: null });
  });
});
