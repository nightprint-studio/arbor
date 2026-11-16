package shop.report;

import static lib.filter.ExactFilter.exact_value;
import static lib.filter.NotFilter.not_value;

import lib.model.Channel;
import org.springframework.data.domain.Page;
import org.springframework.data.domain.Pageable;
import shop.filter.OrderFilter;
import shop.model.Order;
import shop.model.OrderState;
import shop.service.OrdiniService;

public class OrderPages {
    private final OrdiniService ordiniService;

    public OrderPages(OrdiniService ordiniService) {
        this.ordiniService = ordiniService;
    }

    public Page<Order> open() {
        return ordiniService.search_ordini_paged(OrderFilter.builder().stato(not_value(OrderState.ARCHIVIATO)).build(), Pageable.unpaged());
    }

    public Page<Order> fromPortal(int page) {
        return ordiniService.search_ordini_paged(OrderFilter.builder().applicativo(exact_value(Channel.PORTALE)).build(), Pageable.of(page, 20));
    }
}
