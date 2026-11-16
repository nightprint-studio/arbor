package shop.model;

import lombok.Data;

@Data
public class Customer {
    private String code;
    private String name;
    /** One of {@link StatiCliente}. */
    private String stato;
}
