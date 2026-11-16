package shop.model;

import lib.model.Channel;
import lombok.Data;

@Data
public class Order {
    private String code;
    private OrderState stato;
    private Channel channel;
    private Direction direction;
}
