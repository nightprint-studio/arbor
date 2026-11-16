package shop.service;

/** An operation on an order that is already closed. */
public class OrdineChiusoException extends RuntimeException {
    public OrdineChiusoException(String message) {
        super(message);
    }
}
