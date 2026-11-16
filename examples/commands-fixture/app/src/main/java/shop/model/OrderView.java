package shop.model;

import lombok.Data;

/** A row of the `VW_ORDINI_FULL` view. */
@Data
public class OrderView {
    private String code;
    private OrderState stato;
    private String username;
}
