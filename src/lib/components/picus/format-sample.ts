/**
 * The script the formatter settings page formats. It is written *unformatted on purpose* — mixed
 * spacing, everything on a few long lines, comments in both places — so that every group of options
 * changes something visible: keyword and function case, joins, an AND / OR chain, a subquery, a
 * CASE, a window, a CTE, a VALUES list and an upsert.
 */
export const FORMAT_SAMPLE = `-- open orders, with the customer running total
with recent as (select o.id, o.customer_id, o.total from orders o where o.created > now() - interval '30 days' and o.status <> 'CLOSED')
select r.id, c.name, coalesce(c.region, 'n/a') as region, r.total::numeric(12,2) as total,
  case when r.total > 1000 then 'big' when r.total > 100 then 'medium' else 'small' end as size, -- by amount
  sum(r.total) over (partition by r.customer_id order by r.id) as running
from recent r inner join customers c on c.id = r.customer_id and c.active left join regions g on g.id = c.region_id
where r.total > 10 and (c.vip or c.age > 65) and exists (select 1 from payments p where p.order_id = r.id)
group by r.id, c.name, c.region, r.total having count(*) >= 1 order by r.total desc, c.name limit 50;

insert into audit (who, what, happened) values ('batch', 'closed', now()), ('batch', 'archived', now())
on conflict (who, what) do update set happened = excluded.happened, n = audit.n + 1 where audit.happened < excluded.happened returning who;

update orders set status = 'CLOSED', closed_at = now() from customers c where c.id = orders.customer_id and c.active is false;
`;
