package shop.report;

import static lib.filter.ExactFilter.exact_value;

import java.util.List;
import shop.filter.OrderFilter;
import shop.model.Order;
import shop.model.OrderState;
import shop.service.OrdiniService;

public class SentOrdersReport {
    private final OrdiniService ordiniService;

    public SentOrdersReport(OrdiniService ordiniService) {
        this.ordiniService = ordiniService;
    }

    public int sent() {
        List<Order> ordini = ordiniService.search_ordini(OrderFilter.builder().stato(exact_value(OrderState.INVIATO)).build());
        return ordini.size();
    }
}
