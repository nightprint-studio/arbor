package shop.report;

import java.util.List;
import shop.model.Customer;
import shop.model.StatiCliente;
import shop.service.CustomerService;

public class ActiveCustomers {
    private final CustomerService customerService;

    public ActiveCustomers(CustomerService customerService) {
        this.customerService = customerService;
    }

    public List<Customer> list() {
        return customerService.findByStato(StatiCliente.ATTIVO);
    }
}
