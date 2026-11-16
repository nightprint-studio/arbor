package shop.service;

import java.util.List;
import shop.model.Customer;

public interface CustomerService {
    /** @param stato one of {@link shop.model.StatiCliente} */
    List<Customer> findByStato(String stato);
}
