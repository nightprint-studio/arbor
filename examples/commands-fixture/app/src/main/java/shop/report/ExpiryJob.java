package shop.report;

import static lib.filter.ExactFilter.exact_value;

import java.util.List;
import lib.model.Channel;
import shop.filter.OrderFilter;
import shop.model.Order;
import shop.model.OrderState;
import shop.service.OrdineChiusoException;
import shop.service.OrdiniService;

public class ExpiryJob {
    private final OrdiniService ordiniService;

    public ExpiryJob(OrdiniService ordiniService) {
        this.ordiniService = ordiniService;
    }

    public void run() {
        List<Order> ordini = ordiniService.search_ordini(OrderFilter.builder().stato(exact_value(OrderState.INVIATO)).build());
        for (Order ordine : ordini) {
            if (ordiniService.is_ordine_scaduto(ordine)) {
                ordine.setStato(OrderState.SCADUTO);
            }
        }
        long fromApi = ordiniService.count_ordini(OrderFilter.builder().stato(exact_value(OrderState.SCADUTO)).applicativo(exact_value(Channel.API)).build());
        if (fromApi < 0) {
            throw new OrdineChiusoException("negative count");
        }
    }
}
