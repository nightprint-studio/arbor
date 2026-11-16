package shop.service;

import lib.model.ArchivedOrder;
import java.util.List;
import java.util.Optional;
import org.springframework.data.domain.Page;
import org.springframework.data.domain.Pageable;
import shop.filter.OrderFilter;
import shop.model.Order;

public interface OrdiniService {
    List<Order> search_ordini(OrderFilter f);

    Optional<Order> find_ordine(OrderFilter f);

    long count_ordini(OrderFilter f);

    Page<Order> search_ordini_paged(OrderFilter f, Pageable p);

    boolean is_ordine_scaduto(Order o);

    List<ArchivedOrder> lista_archiviati(int anno);
}
