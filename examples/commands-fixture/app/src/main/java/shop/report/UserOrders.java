package shop.report;

import java.util.List;
import shop.filter.OrderUserFilter;
import shop.model.OrderView;
import shop.repository.VwOrdiniFullRepository;

public class UserOrders {
    private final VwOrdiniFullRepository vwOrdiniFullRepository;

    public UserOrders(VwOrdiniFullRepository vwOrdiniFullRepository) {
        this.vwOrdiniFullRepository = vwOrdiniFullRepository;
    }

    public List<OrderView> of(String username) {
        return vwOrdiniFullRepository.list_all_ordini_for_user(OrderUserFilter.builder().username(username).build());
    }
}
