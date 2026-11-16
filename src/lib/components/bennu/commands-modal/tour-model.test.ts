import { describe, expect, it } from 'vitest';
import { placeCard, TOUR_STEPS } from './tour-model';

const bounds = { left: 0, top: 0, width: 1000, height: 700 };
const card = { width: 380, height: 200 };

describe('tour', () => {
  it('starts in the editor and ends on what was taught', () => {
    expect(TOUR_STEPS[0].picture).toBe('type');
    expect(TOUR_STEPS.filter((s) => s.target).every((s) => !!s.section)).toBe(true);
  });

  it('centres a step without a target', () => {
    expect(placeCard(null, card, bounds)).toEqual({ left: 310, top: 250 });
  });

  it('goes right of the target when it fits', () => {
    expect(placeCard({ left: 10, top: 100, width: 200, height: 40 }, card, bounds)).toEqual({ left: 222, top: 100 });
  });

  it('goes below a wide target, and above one at the bottom', () => {
    expect(placeCard({ left: 100, top: 100, width: 800, height: 40 }, card, bounds)).toEqual({ left: 100, top: 152 });
    expect(placeCard({ left: 100, top: 600, width: 800, height: 60 }, card, bounds)).toEqual({ left: 100, top: 388 });
  });

  it('stays inside the bounds', () => {
    const p = placeCard({ left: 900, top: 650, width: 90, height: 40 }, card, bounds);
    expect(p.left).toBeLessThanOrEqual(1000 - 380 - 12);
    expect(p.top).toBeGreaterThanOrEqual(12);
  });
});
