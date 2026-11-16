package shop.service;

import static lib.filter.ExactFilter.exact_value;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;

import lib.model.Channel;
import org.junit.Before;
import org.junit.Test;
import shop.filter.OrderFilter;
import shop.model.Order;
import shop.model.OrderState;

public class OrdiniServiceTest {
    private InMemoryOrdiniService ordiniService;

    @Before
    public void setUp() {
        ordiniService = new InMemoryOrdiniService();
        ordiniService.orders.add(order("A1", OrderState.BOZZA, Channel.PORTALE));
        ordiniService.orders.add(order("A2", OrderState.CHIUSO, Channel.API));
    }

    @Test
    public void searchesByState() {
        assertEquals(1, ordiniService.search_ordini(OrderFilter.builder().stato(exact_value(OrderState.CHIUSO)).build()).size());
    }

    @Test
    public void findsByStateAndChannel() {
        assertTrue(ordiniService.find_ordine(OrderFilter.builder().stato(exact_value(OrderState.BOZZA)).applicativo(exact_value(Channel.PORTALE)).build()).isPresent());
    }

    private static Order order(String code, OrderState stato, Channel channel) {
        Order o = new Order();
        o.setCode(code);
        o.setStato(stato);
        o.setChannel(channel);
        return o;
    }
}
