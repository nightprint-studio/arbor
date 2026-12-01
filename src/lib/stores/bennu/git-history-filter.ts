/** Which commits a history shows: one author's (part of the name), since a number of days ago. */
export interface GitHistoryFilter {
  author?: string;
  days?: number;
}

/** The entries a filter keeps — `today` passed in, so it is testable. Dates are `YYYY-MM-DD`. */
export function filterHistory<T extends { author: string; date: string }>(entries: T[], filter: GitHistoryFilter, today: Date): T[] {
  const author = filter.author?.toLowerCase();
  const since = filter.days ? new Date(today.getTime() - filter.days * 86_400_000).toISOString().slice(0, 10) : null;
  return entries.filter((e) => (!author || e.author.toLowerCase().includes(author)) && (!since || e.date >= since));
}
