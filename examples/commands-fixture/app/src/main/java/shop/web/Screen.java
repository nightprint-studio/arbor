package shop.web;

import static lib.filter.ExactFilter.exact_value;

import lombok.val;
import shop.filter.OrderFilter;
import shop.model.Order;
import shop.repository.VwOrdiniFullRepository;
import shop.service.CustomerService;
import shop.service.OrdiniService;

/** Where the commands of `cases.txt` are typed: the line with the marker, inside `show`. */
public class Screen {
    private final OrdiniService ordiniService;
    private final VwOrdiniFullRepository vwOrdiniFullRepository;
    private final CustomerService customerService;

    public Screen(OrdiniService ordiniService, VwOrdiniFullRepository vwOrdiniFullRepository, CustomerService customerService) {
        this.ordiniService = ordiniService;
        this.vwOrdiniFullRepository = vwOrdiniFullRepository;
        this.customerService = customerService;
    }

    public void show(Order ordine) {
        val lista_arc = ordiniService.lista_archiviati(2024);
        // CARET
    }

    private Order ordineOrFail(String codice) {
        return ordiniService.find_ordine(OrderFilter.builder().codice(exact_value(codice)).build())
            .orElseThrow(() -> new IllegalStateException("ordine " + codice + " non trovato"));
    }
}
