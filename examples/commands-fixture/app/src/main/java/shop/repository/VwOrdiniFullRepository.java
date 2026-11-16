package shop.repository;

import java.util.List;
import shop.filter.OrderUserFilter;
import shop.model.OrderView;

public interface VwOrdiniFullRepository {
    List<OrderView> list_all_ordini_for_user(OrderUserFilter f);
}
