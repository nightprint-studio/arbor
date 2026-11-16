package shop.report;

import java.util.Optional;
import lib.filter.ExactFilter;
import lib.filter.LikeFilter;
import shop.filter.OrderFilter;
import shop.model.Order;
import shop.service.OrdiniService;
import shop.support.Check;

public class OrderLookup {
    private final OrdiniService ordiniService;

    public OrderLookup(OrdiniService ordiniService) {
        this.ordiniService = ordiniService;
    }

    public Optional<Order> byCode(String code) {
        Check.notNull(code, "code");
        return ordiniService.find_ordine(OrderFilter.builder().codice(ExactFilter.exact_value(code)).build());
    }

    public Order getByCode(String code) {
        return ordiniService.find_ordine(OrderFilter.builder().codice(ExactFilter.exact_value(code)).build())
            .orElseThrow(() -> new IllegalStateException("ordine " + code + " non trovato"));
    }

    public long containing(String text) {
        Check.notNull(text, "text");
        return ordiniService.count_ordini(OrderFilter.builder().codice(LikeFilter.like_value(text)).build());
    }
}
