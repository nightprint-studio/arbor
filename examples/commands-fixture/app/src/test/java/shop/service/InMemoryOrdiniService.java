package shop.service;

import java.util.ArrayList;
import java.util.List;
import java.util.Optional;
import org.springframework.data.domain.Page;
import org.springframework.data.domain.Pageable;
import shop.filter.OrderFilter;
import shop.model.Order;
import shop.model.OrderState;

/** A list of orders searched in memory. */
public class InMemoryOrdiniService implements OrdiniService {
    final List<Order> orders = new ArrayList<>();

    @Override
    public List<Order> search_ordini(OrderFilter f) {
        return orders.stream()
                .filter(o -> f.getStato() == null || f.getStato().test(o.getStato()))
                .filter(o -> f.getApplicativo() == null || f.getApplicativo().test(o.getChannel()))
                .filter(o -> f.getCodice() == null || f.getCodice().test(o.getCode()))
                .toList();
    }

    @Override
    public Optional<Order> find_ordine(OrderFilter f) {
        return search_ordini(f).stream().findFirst();
    }

    @Override
    public long count_ordini(OrderFilter f) {
        return search_ordini(f).size();
    }

    @Override
    public Page<Order> search_ordini_paged(OrderFilter f, Pageable p) {
        return Page.of(search_ordini(f));
    }

    @Override
    public boolean is_ordine_scaduto(Order o) {
        return o.getStato() == OrderState.SCADUTO;
    }

    @Override
    public List<lib.model.ArchivedOrder> lista_archiviati(int anno) {
        return List.of();
    }
}
