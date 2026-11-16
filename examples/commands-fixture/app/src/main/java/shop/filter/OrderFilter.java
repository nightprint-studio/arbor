package shop.filter;

import lib.filter.PredicateFilter;
import lib.model.Channel;
import lombok.Builder;
import lombok.Getter;
import shop.model.OrderState;

@Getter
@Builder
public class OrderFilter {
    private PredicateFilter<OrderState> stato;
    private PredicateFilter<Channel> applicativo;
    private PredicateFilter<String> codice;
}
