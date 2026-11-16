package shop.report;

import lib.model.Channel;
import shop.model.Order;
import shop.model.OrderState;
import shop.support.Labels;

/** The only user of {@link Labels}: the constants are texts, never search values. */
public class OrderBadge {
    public String text(Order ordine) {
        if (ordine.getStato() == OrderState.BOZZA) {
            return Labels.BOZZA_LABEL;
        }
        return ordine.getChannel() == Channel.BACKOFFICE ? Labels.WSDM : ordine.getCode();
    }
}
