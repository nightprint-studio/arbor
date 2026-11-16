package shop.model;

import java.math.BigDecimal;
import lombok.Data;

@Data
public class Invoice {
    private String number;
    private BigDecimal amount;
    private Order order;
}
